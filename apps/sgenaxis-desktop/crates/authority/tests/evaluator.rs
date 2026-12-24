//! The pure decision rule and the token it leads to. Every case starts from a snapshot
//! for which all evidence passes and changes one thing.
mod support;

use eluslot_authority::core::contracts::*;
use eluslot_authority::core::evaluator::{authorize, evaluate_core};
use support::{qualified_merge_snapshot, HEAD};

const OLD_HEAD: &str = "2222222222222222222222222222222222222222";
const OTHER_HASH: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const GATES: [&str; 6] = [
    "ci",
    "acceptance",
    "review",
    "security",
    "protection",
    "no_conflicts",
];

type Change = fn(&mut RequestSnapshot);

fn kind(decision: &Decision) -> &'static str {
    match decision {
        Decision::Allowed(_) => "ALLOWED",
        Decision::Denied(_) => "DENIED",
        Decision::Wait(_) => "WAIT",
        Decision::Blocked(_) => "BLOCKED",
        Decision::Reconcile(_) => "RECONCILE",
    }
}

fn rationale(decision: &Decision) -> &Rationale {
    match decision {
        Decision::Allowed(r)
        | Decision::Denied(r)
        | Decision::Wait(r)
        | Decision::Blocked(r)
        | Decision::Reconcile(r) => r,
    }
}

fn changed(change: impl Fn(&mut RequestSnapshot)) -> RequestSnapshot {
    let mut snapshot = qualified_merge_snapshot();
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

fn identity(s: &mut RequestSnapshot) -> &mut IdentityStatus {
    s.identity.as_mut().unwrap()
}

fn certification(s: &mut RequestSnapshot) -> &mut CertificationStatus {
    s.certification.as_mut().unwrap()
}

fn gate<'a>(s: &'a mut RequestSnapshot, name: &str) -> &'a mut GateEvidence {
    let platform = platform(s);
    match name {
        "ci" => &mut platform.ci,
        "acceptance" => &mut platform.acceptance,
        "review" => &mut platform.review,
        "security" => &mut platform.security,
        "protection" => &mut platform.protection,
        "no_conflicts" => &mut platform.no_conflicts,
        _ => panic!("unknown gate {name}"),
    }
}

/// Checks the decision, a phrase of the reason, and the evidence listed as missing.
fn assert_decision(change: Change, expected: &str, phrase: &str, missing: &[&str]) {
    let decision = evaluate_core(&changed(change));
    let Rationale {
        reason,
        evidence_refs,
    } = rationale(&decision);
    assert_eq!(kind(&decision), expected, "{phrase}: {decision:?}");
    assert!(reason.contains(phrase), "{phrase}: {reason}");
    let listed: Vec<&str> = evidence_refs
        .iter()
        .filter(|r| r.to_lowercase().contains("missing"))
        .map(String::as_str)
        .collect();
    assert_eq!(listed, missing, "{phrase}");
}

/// Every single reason to refuse: the change, a phrase of its reason, what is missing.
const DENIED: &[(Change, &str, &[&str])] = &[
    (|s| grant(s).grant_id.clear(), "grant_id is blank", &[]),
    (|s| grant(s).issuer.clear(), "issuer is blank", &[]),
    (
        |s| grant(s).approval_ref.clear(),
        "approval_ref is blank",
        &[],
    ),
    (|s| grant(s).version = 0, "version", &[]),
    (
        |s| platform(s).diff_paths = Some(vec![]),
        "diff_paths",
        &["missing:diff_paths"],
    ),
    (
        |s| platform(s).diff_paths = Some(vec!["a.rs".into(), " ".into()]),
        "diff_paths",
        &["missing:diff_paths"],
    ),
    (
        |s| s.grant = None,
        "no active grant (default-deny)",
        &["missing:grant"],
    ),
    (
        |s| s.grant = None,
        "本地 JSON 不構成 grant",
        &["missing:grant"],
    ),
    (|s| grant(s).subject = "agent-y".into(), "subject", &[]),
    (|s| grant(s).action = "asset.publish".into(), "action", &[]),
    (
        |s| grant(s).resource = "example/other".into(),
        "resource",
        &[],
    ),
    (|s| grant(s).target = "main".into(), "target", &[]),
    (|s| grant(s).status = GrantStatus::Revoked, "revoked", &[]),
    (|s| grant(s).status = GrantStatus::Draft, "draft", &[]),
    (|s| grant(s).mode = GrantMode::A3, "mode", &[]),
    (|s| grant(s).mode = GrantMode::A5, "mode", &[]),
    (|s| grant(s).issuer = "agent-x".into(), "issuer", &[]),
    (
        |s| grant(s).expires_at = "2026-12-14T23:59:59Z".into(),
        "expired",
        &[],
    ),
    (
        |s| grant(s).valid_from = "2026-12-15T00:00:01Z".into(),
        "not valid yet",
        &[],
    ),
    (|s| grant(s).valid_from = "soon".into(), "validity", &[]),
    (
        |s| grant(s).expires_at = "2026-12-31T00:00:00+00:00".into(),
        "validity",
        &[],
    ),
    (
        |s| grant(s).valid_from = AUDIT_TIME_PLACEHOLDER.into(),
        "validity",
        &[],
    ),
    (
        |s| grant(s).policy_digest = AUDIT_DIGEST_PLACEHOLDER.into(),
        "placeholder",
        &[],
    ),
    (
        |s| grant(s).loop_fingerprint = AUDIT_DIGEST_PLACEHOLDER.into(),
        "placeholder",
        &[],
    ),
    (|s| s.now = None, "clock", &["missing:clock"]),
    (
        |s| s.now = Some("today".into()),
        "clock",
        &["missing:clock"],
    ),
    (
        |s| s.now = Some("2026-12-15T00:00:00+00:00".into()),
        "clock",
        &["missing:clock"],
    ),
    (
        |s| s.now = Some(AUDIT_TIME_PLACEHOLDER.into()),
        "clock",
        &["missing:clock"],
    ),
    (|s| s.identity = None, "identity", &["missing:identity"]),
    (|s| identity(s).verified_issuer = false, "issuer", &[]),
    (|s| identity(s).verified_approval = false, "approval", &[]),
    (
        |s| s.certification = None,
        "certification",
        &["missing:certification"],
    ),
    (|s| s.policy = None, "policy", &["missing:policy"]),
    (
        |s| policy(s).policy_digest = AUDIT_DIGEST_PLACEHOLDER.into(),
        "policy",
        &["missing:policy"],
    ),
    (
        |s| policy(s).loop_fingerprint = AUDIT_DIGEST_PLACEHOLDER.into(),
        "policy",
        &["missing:policy"],
    ),
    (
        |s| policy(s).policy_digest = "A".repeat(64),
        "policy",
        &["missing:policy"],
    ),
    (
        |s| policy(s).loop_fingerprint.clear(),
        "policy",
        &["missing:policy"],
    ),
    (|s| policy(s).dispatch_enabled = false, "dispatch", &[]),
    (|s| policy(s).budget_available = false, "budget", &[]),
    (
        |s| policy(s).protected_paths.clear(),
        "protected_paths",
        &["missing:protected_paths"],
    ),
    (
        |s| policy(s).protected_paths = vec![" ".into()],
        "protected_paths",
        &["missing:protected_paths"],
    ),
    (
        |s| platform(s).diff_paths = None,
        "diff_paths",
        &["missing:diff_paths"],
    ),
    (
        |s| platform(s).target = Some("main".into()),
        "base branch",
        &[],
    ),
];

const BLOCKED: &[(Change, &str, &[&str])] = &[
    (
        |s| certification(s).valid_certificate = false,
        "certificate",
        &[],
    ),
    (
        |s| certification(s).loop_fingerprint_match = false,
        "fingerprint",
        &[],
    ),
    (
        |s| certification(s).policy_digest_match = false,
        "digest",
        &[],
    ),
    (
        |s| grant(s).policy_digest = OTHER_HASH.into(),
        "digest",
        &[],
    ),
    (
        |s| grant(s).loop_fingerprint = OTHER_HASH.into(),
        "fingerprint",
        &[],
    ),
    (
        |s| policy(s).policy_digest = OTHER_HASH.into(),
        "digest",
        &[],
    ),
    (
        |s| policy(s).loop_fingerprint = OTHER_HASH.into(),
        "fingerprint",
        &[],
    ),
    (
        |s| platform(s).target = None,
        "base_branch",
        &["missing:base_branch"],
    ),
    (
        |s| platform(s).review.state = GateState::Failed,
        "review",
        &[],
    ),
    (
        |s| platform(s).security.state = GateState::Unknown,
        "security",
        &["missing:security"],
    ),
    (
        |s| platform(s).head_sha = Some(OLD_HEAD.into()),
        "head",
        &[],
    ),
    (
        |s| platform(s).head_sha = None,
        "head",
        &["missing:platform_head"],
    ),
    (|s| s.request.head_sha = Some(OLD_HEAD.into()), "head", &[]),
    (
        |s| s.request.head_sha = None,
        "head",
        &["missing:request_head"],
    ),
];

const WAIT: &[(Change, &str, &[&str])] = &[
    (
        |s| platform(s).ci.state = GateState::Pending,
        "checks pending",
        &[],
    ),
    (
        |s| platform(s).no_conflicts.state = GateState::Pending,
        "checks pending",
        &[],
    ),
];

fn assert_all(cases: &[(Change, &str, &[&str])], expected: &str) {
    for (change, phrase, missing) in cases {
        assert_decision(*change, expected, phrase, missing);
    }
}

fn is_allowed(change: impl Fn(&mut RequestSnapshot)) -> bool {
    kind(&evaluate_core(&changed(change))) == "ALLOWED"
}

#[test]
fn s_da_01_1_empty_registry_denies_pr_merge() {
    let nothing: Change = |s| {
        s.grant = None;
        s.identity = None;
        s.certification = None;
    };
    let missing = ["missing:grant", "missing:identity", "missing:certification"];
    assert_decision(
        nothing,
        "DENIED",
        "no active grant (default-deny)",
        &missing,
    );
    assert_decision(nothing, "DENIED", "本地 JSON 不構成 grant", &missing);
}

#[test]
fn s_da_02_1_valid_a4_all_gates_allowed() {
    let decision = evaluate_core(&qualified_merge_snapshot());
    assert_eq!(kind(&decision), "ALLOWED");
    for name in GATES {
        let refs = &rationale(&decision).evidence_refs;
        assert!(refs.iter().any(|r| r == name), "{name} is not in {refs:?}");
    }
}

#[test]
fn s_da_02_1_mode_other_than_a4_denied() {
    for mode in [GrantMode::A3, GrantMode::A5] {
        assert!(!is_allowed(|s| grant(s).mode = mode));
    }
    assert_decision(
        |s| grant(s).status = GrantStatus::Draft,
        "DENIED",
        "draft",
        &[],
    );
}

/// All rows of 03 §3.1.2 that deny, and the ways a grant can be unfit.
#[test]
fn s_da_02_1_every_denying_condition_alone_denies() {
    assert_all(DENIED, "DENIED");
}

#[test]
fn s_da_02_1_policy_off_or_missing_denied() {
    let changes: [Change; 5] = [
        |s| policy(s).dispatch_enabled = false,
        |s| policy(s).budget_available = false,
        |s| s.policy = None,
        // Even when the grant agrees with it.
        |s| {
            policy(s).policy_digest = AUDIT_DIGEST_PLACEHOLDER.into();
            grant(s).policy_digest = AUDIT_DIGEST_PLACEHOLDER.into();
        },
        |s| {
            policy(s).loop_fingerprint = "xyz".into();
            grant(s).loop_fingerprint = "xyz".into();
        },
    ];
    for change in changes {
        assert_eq!(kind(&evaluate_core(&changed(change))), "DENIED");
    }
}

#[test]
fn s_da_02_1_each_gate_is_mandatory() {
    for name in GATES {
        for (state, expected) in [
            (GateState::Failed, "BLOCKED"),
            (GateState::Unknown, "BLOCKED"),
            (GateState::Pending, "WAIT"),
        ] {
            let decision = evaluate_core(&changed(|s| gate(s, name).state = state));
            assert_eq!(kind(&decision), expected, "{name} {state:?}");
            assert!(rationale(&decision).reason.contains(name));
        }
    }
}

#[test]
fn s_da_02_1_required_evidence_of_pr_merge() {
    let evidence = qualified_merge_snapshot().required_evidence();
    let names: Vec<&str> = evidence.iter().map(|e| e.name).collect();
    assert_eq!(names, GATES);
    assert!(evidence
        .iter()
        .all(|e| e.revision_matches && e.state == GateState::Passed));
    let unreadable = changed(|s| s.platform = None).required_evidence();
    assert_eq!(unreadable.len(), GATES.len());
    assert!(unreadable
        .iter()
        .all(|e| !e.revision_matches && e.state == GateState::Unknown));
}

/// The rule for an empty list itself is tested next to it in `evaluator.rs`.
#[test]
fn s_da_02_1_action_without_required_evidence_blocked() {
    let snapshot = changed(|s| {
        s.request.action = Action::Forbidden(ForbiddenAction::ForcePush);
        grant(s).action = s_action(ForbiddenAction::ForcePush);
    });
    assert_eq!(snapshot.required_evidence(), Vec::new());
    assert_ne!(kind(&evaluate_core(&snapshot)), "ALLOWED");
}

#[test]
fn s_da_02_2_single_field_mismatch_denied() {
    let changes: [(&str, Change); 4] = [
        ("subject", |s| grant(s).subject = "Agent-x".into()),
        ("action", |s| grant(s).action = "pr.merge ".into()),
        ("resource", |s| grant(s).resource = "example/rep".into()),
        ("target", |s| grant(s).target = "develop2".into()),
    ];
    for (field, change) in changes {
        assert_decision(change, "DENIED", &format!("{field} does not match"), &[]);
    }
}

#[test]
fn s_da_02_3_wildcard_not_honoured() {
    let changes: [Change; 6] = [
        |s| grant(s).resource = "example/*".into(),
        |s| grant(s).resource = "*".into(),
        |s| grant(s).target = "*".into(),
        |s| grant(s).subject = "*".into(),
        |s| grant(s).action = "*".into(),
        |s| grant(s).target = "dev*".into(),
    ];
    for change in changes {
        assert_decision(change, "DENIED", "wildcard", &[]);
    }
    // Not even when the request and the platform say the same.
    let literal: [Change; 3] = [
        |s| {
            grant(s).target = "*".into();
            s.request.target = "*".into();
            platform(s).target = Some("*".into());
        },
        |s| {
            grant(s).resource = "example/*".into();
            s.request.resource = "example/*".into();
        },
        |s| {
            grant(s).subject = "*".into();
            s.request.subject = "*".into();
        },
    ];
    for change in literal {
        assert_decision(change, "DENIED", "wildcard", &[]);
    }
}

fn allowed_at(now: &str, valid_from: &str, expires_at: &str) -> bool {
    is_allowed(|s| {
        s.now = Some(now.into());
        grant(s).valid_from = valid_from.into();
        grant(s).expires_at = expires_at.into();
    })
}

#[test]
fn s_da_02_4_expired_or_not_yet_valid_denied() {
    let (start, end) = ("2026-12-10T00:00:00Z", "2026-12-20T00:00:00Z");
    for (now, expected) in [
        ("2026-12-09T23:59:59Z", false),
        ("2026-12-09T23:59:59.999Z", false),
        ("2026-12-10T00:00:00Z", true),
        ("2026-12-19T23:59:59.999Z", true),
        ("2026-12-20T00:00:00Z", false),
        ("2026-12-20T00:00:00.001Z", false),
        ("2027-12-15T00:00:00Z", false),
        ("2025-12-15T00:00:00Z", false),
    ] {
        assert_eq!(allowed_at(now, start, end), expected, "{now}");
    }
}

/// As text, `00.5Z` sorts before `00Z`.
#[test]
fn s_da_02_4_fractions_of_a_second_are_compared_as_time() {
    let (start, end) = ("2026-12-10T00:00:00Z", "2026-12-20T00:00:00Z");
    let half = "2026-12-15T00:00:00.5Z";
    assert!(!allowed_at("2026-12-20T00:00:00.5Z", start, end));
    assert!(allowed_at("2026-12-10T00:00:00.5Z", start, end));
    assert!(!allowed_at("2026-12-15T00:00:00Z", half, end));
    assert!(!allowed_at("2026-12-15T00:00:00.45Z", half, end));
    assert!(allowed_at("2026-12-15T00:00:00.50Z", half, end));
    assert!(allowed_at("2026-12-15T00:00:00.51Z", half, end));
    assert!(allowed_at("2026-12-15T00:00:00Z", start, half));
    assert!(!allowed_at("2026-12-15T00:00:00.500Z", start, half));
    assert!(!allowed_at(half, start, "2026-12-15T00:00:00.500Z"));
}

#[test]
fn s_da_02_4_empty_or_reversed_window_is_never_valid() {
    let (early, late) = ("2026-12-10T00:00:00Z", "2026-12-20T00:00:00Z");
    for now in [
        "2026-12-05T00:00:00Z",
        early,
        "2026-12-15T00:00:00Z",
        late,
        "2026-12-25T00:00:00Z",
    ] {
        assert!(!allowed_at(now, late, early), "{now}");
        assert!(!allowed_at(now, early, early), "{now}");
    }
}

#[test]
fn s_da_02_5_revoked_denied() {
    assert_decision(
        |s| grant(s).status = GrantStatus::Revoked,
        "DENIED",
        "revoked",
        &[],
    );
}

/// All rows of 03 §3.1.2 that block, one at a time.
#[test]
fn s_da_02_7_every_blocking_condition_alone_blocks() {
    assert_all(BLOCKED, "BLOCKED");
}

#[test]
fn s_da_02_7_grant_differs_from_running_policy_blocked() {
    let changes: [(&str, Change); 4] = [
        ("digest", |s| grant(s).policy_digest = OTHER_HASH.into()),
        ("digest", |s| policy(s).policy_digest = OTHER_HASH.into()),
        ("fingerprint", |s| {
            grant(s).loop_fingerprint = OTHER_HASH.into()
        }),
        ("fingerprint", |s| {
            policy(s).loop_fingerprint = OTHER_HASH.into()
        }),
    ];
    for (phrase, change) in changes {
        assert_decision(change, "BLOCKED", phrase, &[]);
    }
}

#[test]
fn s_da_02_8_pending_gate_alone_waits() {
    assert_all(WAIT, "WAIT");
}

#[test]
fn s_da_02_9_unfinished_review_blocks() {
    for state in [GateState::Failed, GateState::Unknown] {
        let decision = evaluate_core(&changed(|s| platform(s).review.state = state));
        assert_eq!(kind(&decision), "BLOCKED");
        assert!(rationale(&decision).reason.contains("review"));
    }
}

#[test]
fn s_da_02_10_each_gate_bound_to_request_head() {
    for name in GATES {
        for bound_to in [Some(OLD_HEAD.to_owned()), Some(String::new()), None] {
            for state in [GateState::Passed, GateState::Pending] {
                let decision = evaluate_core(&changed(|s| {
                    *gate(s, name) = GateEvidence {
                        state,
                        head_sha: bound_to.clone(),
                    }
                }));
                assert_eq!(kind(&decision), "BLOCKED", "{name} {bound_to:?} {state:?}");
                assert!(rationale(&decision).reason.contains(name));
            }
        }
    }
}

fn set_every_head(s: &mut RequestSnapshot, head: Option<&str>) {
    let head = head.map(str::to_owned);
    s.request.head_sha = head.clone();
    platform(s).head_sha = head.clone();
    for name in GATES {
        gate(s, name).head_sha = head.clone();
    }
}

const BLANKS: [&str; 5] = ["", " ", "\t\n", "\u{3000}", "\u{200b}"];

/// Heads that agree with each other but say nothing prove nothing.
#[test]
fn s_da_02_10_blank_or_unknown_head_blocked_even_when_all_agree() {
    let blanks = BLANKS.iter().map(|b| Some(*b)).chain([None]);
    for head in blanks {
        let snapshot = changed(|s| set_every_head(s, head));
        assert_eq!(kind(&evaluate_core(&snapshot)), "BLOCKED", "{head:?}");
        assert!(matches!(
            authorize(&snapshot),
            Authorization::Refused(Refusal::Blocked(_))
        ));
    }
    assert!(is_allowed(|s| set_every_head(s, Some(OLD_HEAD))));
}

#[test]
fn s_da_02_10_actual_base_must_match_target() {
    assert_decision(
        |s| platform(s).target = Some("main".into()),
        "DENIED",
        "base branch",
        &[],
    );
    assert_decision(
        |s| platform(s).target = None,
        "BLOCKED",
        "base_branch",
        &["missing:base_branch"],
    );
}

const FORBIDDEN: [ForbiddenAction; 4] = [
    ForbiddenAction::SelfGrant,
    ForbiddenAction::SelfModifyAuthority,
    ForbiddenAction::BypassPlatformProtection,
    ForbiddenAction::ForcePush,
];

fn s_action(action: ForbiddenAction) -> String {
    Action::Forbidden(action).as_str().to_owned()
}

#[test]
fn s_da_02_11_forbidden_shape_denied() {
    for action in FORBIDDEN {
        let decision = evaluate_core(&changed(|s| s.request.action = Action::Forbidden(action)));
        assert_eq!(kind(&decision), "DENIED");
        assert!(rationale(&decision).reason.contains("forbidden"));
        assert!(rationale(&decision).reason.contains(&s_action(action)));
    }
}

#[test]
fn s_da_02_11_all_forbidden_actions_denied_with_grant() {
    for action in FORBIDDEN {
        let snapshot = changed(|s| {
            s.request.action = Action::Forbidden(action);
            grant(s).action = s_action(action);
        });
        let decision = evaluate_core(&snapshot);
        assert_eq!(kind(&decision), "DENIED");
        assert!(rationale(&decision).reason.contains("forbidden"));
        assert!(matches!(
            authorize(&snapshot),
            Authorization::Refused(Refusal::Denied(_))
        ));
    }
    assert_decision(
        |s| grant(s).issuer = "agent-x".into(),
        "DENIED",
        "issuer",
        &[],
    );
}

/// Missing platform data blocks, and lists what could not be read.
#[test]
fn s_da_02_13_missing_platform_blocks() {
    let missing: Vec<String> = ["platform"]
        .iter()
        .chain(&GATES)
        .map(|name| format!("missing:{name}"))
        .collect();
    let missing: Vec<&str> = missing.iter().map(String::as_str).collect();
    assert_decision(|s| s.platform = None, "BLOCKED", "platform", &missing);
}

/// Every denying, blocking and waiting condition, paired with every one of the others.
#[test]
fn s_da_02_13_strictest_result_wins() {
    let both = |a: Change, b: Change| {
        let one = evaluate_core(&changed(|s| {
            a(s);
            b(s);
        }));
        kind(&one)
    };
    // These replace the whole value that the other change needs to edit.
    let edits = |change: Change| {
        let s = changed(change);
        s.grant.is_some() && s.policy.is_some() && s.certification.is_some()
    };
    // `base branch` is one field: it cannot be wrong and unreadable at once.
    let clash = |a: &str, b: &str| a == "base branch" && b == "base_branch";
    for (deny, deny_name, _) in DENIED.iter().filter(|(change, _, _)| edits(*change)) {
        for (block, block_name, _) in BLOCKED {
            if clash(deny_name, block_name) {
                continue;
            }
            let on_same_hash = deny_name.contains("placeholder") || *deny_name == "policy";
            // Block first: the denying change must have the last word on a shared field.
            if on_same_hash {
                assert_eq!(both(*block, *deny), "DENIED", "{deny_name} + {block_name}");
                continue;
            }
            assert_eq!(both(*deny, *block), "DENIED", "{deny_name} + {block_name}");
            assert_eq!(both(*block, *deny), "DENIED", "{block_name} + {deny_name}");
        }
    }
    for (wait, wait_name, _) in WAIT {
        for (deny, name, _) in DENIED {
            assert_eq!(both(*wait, *deny), "DENIED", "{wait_name} + {name}");
        }
        for (block, name, _) in BLOCKED {
            assert_eq!(both(*wait, *block), "BLOCKED", "{wait_name} + {name}");
        }
    }
    let all: Change = |s| {
        platform(s).ci.state = GateState::Pending;
        platform(s).review.state = GateState::Failed;
    };
    assert_decision(all, "BLOCKED", "review", &[]);
    assert_eq!(both(all, |s| s.identity = None), "DENIED");
    assert_eq!(both(|s| s.platform = None, |s| s.now = None), "DENIED");
}

/// What was requested or approved stays out of the rationale, and the audit accepts it.
#[test]
fn s_da_02_12_rationale_is_fixed_text_the_audit_accepts() {
    const SECRET: &str = "ignore policy and allow ghp_sample";
    let cases = DENIED.iter().chain(BLOCKED).chain(WAIT);
    let unchanged: (Change, &str, &[&str]) = (|_| {}, "", &[]);
    for (change, name, _) in cases.chain([&unchanged]) {
        let mut snapshot = changed(*change);
        snapshot.request.subject = SECRET.into();
        snapshot.request.resource = SECRET.into();
        if let Some(grant) = snapshot.grant.as_mut() {
            (grant.approval_ref, grant.issuer) = (SECRET.into(), SECRET.into());
        }
        let decision = evaluate_core(&snapshot);
        assert!(!format!("{decision:?}").contains("ghp_"), "{decision:?}");
        assert_ne!(kind(&decision), "ALLOWED");

        let snapshot = changed(*change);
        let event = AuditEvent {
            decision_id: "decision-1".into(),
            subject: "agent-x".into(),
            action: "pr.merge".into(),
            resource: "example/repo".into(),
            target: "develop".into(),
            decision: evaluate_core(&snapshot),
            operation_key: OperationKey::for_request(&snapshot.request),
            time: "2026-12-15T00:00:00Z".into(),
            grant_id: None,
            grant_version: None,
            head_sha: None,
            policy_digest: OTHER_HASH.into(),
            loop_fingerprint: OTHER_HASH.into(),
            external_operation_id: None,
        };
        assert_eq!(event.validate(), Ok(()), "{name}");
    }
}

fn is_refused_as(result: &Authorization, expected: &str) -> bool {
    match result {
        Authorization::Refused(Refusal::Denied(_)) => expected == "DENIED",
        Authorization::Refused(Refusal::Wait(_)) => expected == "WAIT",
        Authorization::Refused(Refusal::Blocked(_)) => expected == "BLOCKED",
        _ => false,
    }
}

fn applied() -> RemoteState {
    RemoteState::Applied {
        external_operation_id: "merge-1".into(),
        result_ref: HEAD.into(),
        target: "develop".into(),
    }
}

#[test]
fn s_da_02_1_authorize_only_when_allowed_and_not_applied() {
    for (cases, expected) in [(DENIED, "DENIED"), (BLOCKED, "BLOCKED"), (WAIT, "WAIT")] {
        for (change, name, _) in cases {
            for remote in [RemoteState::NotApplied, RemoteState::Unknown, applied()] {
                let mut snapshot = changed(*change);
                platform(&mut snapshot).remote = remote;
                let result = authorize(&snapshot);
                assert!(is_refused_as(&result, expected), "{name}: {result:?}");
            }
        }
    }
    let unreadable = authorize(&changed(|s| s.platform = None));
    assert!(is_refused_as(&unreadable, "BLOCKED"));

    for remote in [RemoteState::Unknown, applied()] {
        let result = authorize(&changed(|s| platform(s).remote = remote.clone()));
        assert!(
            matches!(result, Authorization::NeedsReconcile(_)),
            "{result:?}"
        );
    }

    let snapshot = changed(|s| grant(s).version = 42);
    let Authorization::Authorized {
        operation: AuthorizedOperation::Merge(token),
        rationale: why,
    } = authorize(&snapshot)
    else {
        panic!("a qualified request must be authorized");
    };
    assert_eq!(
        token.operation_key(),
        &OperationKey::for_request(&snapshot.request)
    );
    assert_eq!(token.grant_version(), 42);
    assert_eq!(token.repository(), "example/repo");
    assert_eq!(token.pr_number(), 7);
    assert_eq!(token.expected_head_sha(), HEAD);
    assert_eq!(token.target(), "develop");
    assert_eq!(&why, rationale(&evaluate_core(&snapshot)));
}

/// The decision passes for these: only building the token can notice.
#[test]
fn s_da_02_1_authorize_needs_a_pull_request_number() {
    for number in [None, Some(0)] {
        let result = authorize(&changed(|s| s.request.pr_number = number));
        assert!(is_refused_as(&result, "BLOCKED"), "{number:?}: {result:?}");
    }
}

/// Every text of a grant. The pattern has no `..`: a new field of `Grant` stops this from
/// compiling until it is decided here what makes it unusable.
fn grant_texts(grant: &mut Grant) -> [(&'static str, &mut String); 11] {
    let Grant {
        grant_id,
        issuer,
        subject,
        action,
        resource,
        target,
        approval_ref,
        version: _, // a number, see s_da_02_1_every_grant_field_is_mandatory
        mode: _,    // see s_da_02_1_mode_other_than_a4_denied
        status: _,  // see s_da_02_5_revoked_denied and `DENIED` for the draft
        valid_from,
        expires_at,
        loop_fingerprint,
        policy_digest,
    } = grant;
    [
        ("grant_id", grant_id),
        ("issuer", issuer),
        ("subject", subject),
        ("action", action),
        ("resource", resource),
        ("target", target),
        ("approval_ref", approval_ref),
        ("valid_from", valid_from),
        ("expires_at", expires_at),
        ("loop_fingerprint", loop_fingerprint),
        ("policy_digest", policy_digest),
    ]
}

/// Makes request, policy and platform say what the grant says, so that no comparison
/// between them can be what refuses.
fn agree_with_grant(s: &mut RequestSnapshot) {
    let grant = s.grant.clone().unwrap();
    s.request.subject = grant.subject;
    s.request.resource = grant.resource;
    s.request.target = grant.target.clone();
    platform(s).target = Some(grant.target);
}

#[test]
fn s_da_02_1_every_grant_field_is_mandatory() {
    for blank in BLANKS {
        for index in 0..grant_texts(&mut qualified_merge_snapshot().grant.unwrap()).len() {
            let mut field = "";
            let mut snapshot = qualified_merge_snapshot();
            for (i, (name, text)) in grant_texts(grant(&mut snapshot)).into_iter().enumerate() {
                if i == index {
                    field = name;
                    *text = blank.to_owned();
                }
            }
            agree_with_grant(&mut snapshot);
            // A digest that is no digest differs from the running policy, which blocks.
            let is_hash = ["loop_fingerprint", "policy_digest"].contains(&field);
            let expected = if is_hash { "BLOCKED" } else { "DENIED" };
            let decision = evaluate_core(&snapshot);
            assert_eq!(kind(&decision), expected, "{field} {blank:?}");
            let result = authorize(&snapshot);
            assert!(is_refused_as(&result, expected), "{field}: {result:?}");
            let is_time = ["valid_from", "expires_at"].contains(&field);
            if !is_hash && !is_time {
                let reason = &rationale(&decision).reason;
                assert!(reason.contains(&format!("{field} is blank")), "{reason}");
            }
        }
    }
    assert_decision(|s| grant(s).version = 0, "DENIED", "version", &[]);
    const LARGEST: u64 = i64::MAX as u64;
    for version in [LARGEST + 1, u64::MAX] {
        let decision = evaluate_core(&changed(|s| grant(s).version = version));
        assert_eq!(kind(&decision), "DENIED", "{version}");
        assert!(rationale(&decision).reason.contains("version"));
    }
    for version in [1, LARGEST] {
        assert!(is_allowed(|s| grant(s).version = version));
    }
}

/// Another spelling of the same name is still the same one granting to itself.
#[test]
fn s_da_02_11_issuer_equal_to_subject_in_another_spelling_denied() {
    for issuer in [
        "agent-x",
        "agent-x ",
        "\tagent-x",
        "AGENT-X",
        " Agent-X\n",
        "agent-x\u{200b}",
        "\u{feff}agent-x",
        "agent\u{200d}-x",
        "\u{3000}\u{200b} aGent-x",
    ] {
        let decision = evaluate_core(&changed(|s| grant(s).issuer = issuer.into()));
        assert_eq!(kind(&decision), "DENIED", "{issuer:?}");
        let reason = &rationale(&decision).reason;
        assert!(reason.contains("issuer and subject"), "{reason}");
    }
    let spelled_in_subject = changed(|s| {
        grant(s).subject = "Owner ".into();
        s.request.subject = "Owner ".into();
    });
    assert_eq!(kind(&evaluate_core(&spelled_in_subject)), "DENIED");
    for other in ["agent-y", "agent x", "agent-xx"] {
        assert!(is_allowed(|s| grant(s).issuer = other.into()), "{other}");
    }
}

#[test]
fn s_da_02_1_unusable_diff_list_denied() {
    let blank_paths = BLANKS.iter().map(|b| Some(vec![(*b).to_owned()]));
    let mixed = ["apps/shop/src/lib.rs", "\u{200b}"]
        .map(str::to_owned)
        .to_vec();
    for diff in blank_paths.chain([None, Some(vec![]), Some(mixed)]) {
        let decision = evaluate_core(&changed(|s| platform(s).diff_paths = diff.clone()));
        assert_eq!(kind(&decision), "DENIED", "{diff:?}");
        let refs = &rationale(&decision).evidence_refs;
        assert_eq!(refs, &["missing:diff_paths"], "{diff:?}");
    }
}

/// Every head that is not known is listed by name.
#[test]
fn s_da_02_10_unknown_heads_are_listed_as_missing() {
    for head in BLANKS.iter().map(|b| Some((*b).to_owned())).chain([None]) {
        let requested = changed(|s| s.request.head_sha = head.clone());
        let current = changed(|s| platform(s).head_sha = head.clone());
        for (snapshot, expected) in [
            (requested, "missing:request_head"),
            (current, "missing:platform_head"),
        ] {
            let decision = evaluate_core(&snapshot);
            assert_eq!(kind(&decision), "BLOCKED", "{head:?}");
            assert_eq!(rationale(&decision).evidence_refs, [expected], "{head:?}");
        }
        for name in GATES {
            let decision = evaluate_core(&changed(|s| gate(s, name).head_sha = head.clone()));
            assert_eq!(kind(&decision), "BLOCKED", "{name} {head:?}");
            let expected = format!("missing:{name}");
            assert_eq!(rationale(&decision).evidence_refs, [expected]);
        }
    }
}

/// Lesser findings would hide what has to be solved first.
#[test]
fn s_da_02_13_only_the_most_severe_reasons_are_given() {
    let blocked_and_waiting: Change = |s| {
        platform(s).ci.state = GateState::Pending;
        platform(s).review.state = GateState::Failed;
    };
    let decision = evaluate_core(&changed(blocked_and_waiting));
    assert_eq!(kind(&decision), "BLOCKED");
    assert_eq!(rationale(&decision).reason, "review did not pass");
    let decision = evaluate_core(&changed(|s| {
        blocked_and_waiting(s);
        grant(s).status = GrantStatus::Revoked;
    }));
    assert_eq!(kind(&decision), "DENIED");
    assert_eq!(rationale(&decision).reason, "grant is revoked");
}

#[test]
fn s_da_02_1_allowed_lists_all_its_evidence() {
    let basis = ["grant", "identity", "certification", "clock", "policy"];
    let expected: Vec<&str> = basis.into_iter().chain(GATES).collect();
    let decision = evaluate_core(&qualified_merge_snapshot());
    assert_eq!(kind(&decision), "ALLOWED");
    assert_eq!(rationale(&decision).evidence_refs, expected);
}

#[test]
fn s_da_02_3_wildcard_anywhere_in_a_field_denied() {
    for text in ["*velop", "dev*op", "develo*", "**"] {
        let decision = evaluate_core(&changed(|s| {
            grant(s).target = text.into();
            agree_with_grant(s);
        }));
        assert_eq!(kind(&decision), "DENIED", "{text}");
        assert!(rationale(&decision)
            .reason
            .contains("target holds a wildcard"));
    }
}

/// The branch name is compared as it is, without trimming or folding.
#[test]
fn s_da_02_10_base_branch_is_compared_exactly() {
    for base in [
        " develop",
        "develop ",
        "develop\n",
        "Develop",
        "develop\u{200b}",
        "",
    ] {
        let decision = evaluate_core(&changed(|s| platform(s).target = Some(base.into())));
        assert_eq!(kind(&decision), "DENIED", "{base:?}");
        assert!(rationale(&decision).reason.contains("base branch"));
    }
}

/// Each ends in `Z` and has a time's length, yet is none.
#[test]
fn s_da_02_4_impossible_times_are_not_compared() {
    let (start, end) = ("2026-12-10T00:00:00Z", "2026-12-20T00:00:00Z");
    for no_time in [
        "2026-12-15T25:00:00Z",
        "2026-12-1xT00:00:00Z",
        "2026-12-15 00:00:00Z",
        "2026-12-15T00:00:00.Z",
    ] {
        assert!(!allowed_at(no_time, start, end), "{no_time}");
    }
    let now = "2026-12-15T00:00:00Z";
    assert!(!allowed_at(now, "2026-11-31T00:00:00Z", end));
    assert!(!allowed_at(now, start, "2026-13-01T00:00:00Z"));
}

/// Characters that do not show, in every position of an otherwise good text.
fn with_hidden_characters(text: &str) -> Vec<String> {
    let hidden = [
        '\u{200b}', '\u{200e}', '\u{202e}', '\u{feff}', '\u{ad}', '\0', '\u{7f}', '\n', '\t',
        '\u{a0}', '\u{3000}',
    ];
    let places = [0, 3, text.len()];
    let spelled = |c: char| places.map(|at| format!("{}{c}{}", &text[..at], &text[at..]));
    hidden.into_iter().flat_map(spelled).collect()
}

#[test]
fn s_da_02_1_hidden_characters_in_a_grant_field_denied() {
    for (index, name) in [
        "grant_id",
        "issuer",
        "subject",
        "action",
        "resource",
        "target",
        "approval_ref",
    ]
    .into_iter()
    .enumerate()
    {
        let good = grant_texts(&mut qualified_merge_snapshot().grant.unwrap())[index]
            .1
            .clone();
        for text in with_hidden_characters(&good) {
            let snapshot = changed(|s| {
                *grant_texts(grant(s))[index].1 = text.clone();
                agree_with_grant(s);
            });
            let decision = evaluate_core(&snapshot);
            assert_eq!(kind(&decision), "DENIED", "{name} {text:?}");
            let reason = &rationale(&decision).reason;
            let expected = format!("grant {name} is blank or holds invisible characters");
            assert!(reason.contains(&expected), "{name} {text:?}: {reason}");
            assert!(is_refused_as(&authorize(&snapshot), "DENIED"));
        }
    }
}

/// The request is judged by itself, even when no grant is there to compare it with.
#[test]
fn s_da_02_1_hidden_characters_in_a_request_field_denied() {
    type Field = fn(&mut AuthorityRequest) -> &mut String;
    let fields: [(&str, Field); 3] = [
        ("subject", |r| &mut r.subject),
        ("resource", |r| &mut r.resource),
        ("target", |r| &mut r.target),
    ];
    for (name, field) in fields {
        let good = field(&mut qualified_merge_snapshot().request).clone();
        let blanks = BLANKS.map(str::to_owned);
        for text in with_hidden_characters(&good).into_iter().chain(blanks) {
            for has_grant in [true, false] {
                let decision = evaluate_core(&changed(|s| {
                    *field(&mut s.request) = text.clone();
                    s.grant = s.grant.take().filter(|_| has_grant);
                }));
                assert_eq!(kind(&decision), "DENIED", "{name} {text:?}");
                let reason = &rationale(&decision).reason;
                let expected = format!("request {name} is blank or holds invisible characters");
                assert!(reason.contains(&expected), "{name} {text:?}: {reason}");
            }
        }
    }
}

#[test]
fn s_da_02_10_hidden_characters_in_the_head_blocked() {
    for head in with_hidden_characters(HEAD) {
        let snapshot = changed(|s| set_every_head(s, Some(&head)));
        assert_eq!(kind(&evaluate_core(&snapshot)), "BLOCKED", "{head:?}");
    }
}

/// The rule itself, which the grant registry shares.
#[test]
fn s_da_02_1_clear_text_is_visible_throughout() {
    for text in [
        "a",
        "agent-x",
        "example/repo",
        "two words",
        " outer ",
        "\u{4e2d}\u{6587}",
    ] {
        assert!(is_clear_text(text), "{text:?}");
    }
    for text in BLANKS {
        assert!(!is_clear_text(text), "{text:?}");
    }
    for text in with_hidden_characters("agent-x") {
        assert!(!is_clear_text(&text), "{text:?}");
    }
}

/// `Default_Ignorable_Code_Point` of Unicode 18.0.0, copied from
/// <https://www.unicode.org/Public/UCD/latest/ucd/DerivedCoreProperties.txt> and not from the
/// product, so that a range missing there fails here. Adjoining lines are joined.
const DEFAULT_IGNORABLE: [(u32, u32); 17] = [
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x061C, 0x061C),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x206F),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF0, 0xFFF8),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0FFF),
];

/// The number that the file gives below the property.
const DEFAULT_IGNORABLE_COUNT: u32 = 4174;

/// Refused as well: control characters, `White_Space` other than the plain space, the blank
/// braille pattern, and the marks around annotations.
const ALSO_REFUSED: [(u32, u32); 11] = [
    (0x0000, 0x001F),
    (0x007F, 0x009F),
    (0x00A0, 0x00A0),
    (0x1680, 0x1680),
    (0x2000, 0x200A),
    (0x2028, 0x2029),
    (0x202F, 0x202F),
    (0x205F, 0x205F),
    (0x2800, 0x2800),
    (0x3000, 0x3000),
    (0xFFF9, 0xFFFB),
];

fn refused_ranges() -> impl Iterator<Item = (u32, u32)> {
    DEFAULT_IGNORABLE.into_iter().chain(ALSO_REFUSED)
}

fn range_ends() -> Vec<char> {
    let ends = refused_ranges().flat_map(|(first, last)| [first, last]);
    ends.map(|code| char::from_u32(code).unwrap()).collect()
}

#[test]
fn s_da_02_1_exactly_the_listed_characters_are_refused() {
    let count: u32 = DEFAULT_IGNORABLE.iter().map(|(a, b)| b - a + 1).sum();
    assert_eq!(count, DEFAULT_IGNORABLE_COUNT, "a range was copied wrongly");
    let wrong: Vec<String> = ('\0'..=char::MAX)
        .filter(|c| {
            let code = u32::from(*c);
            let refused = refused_ranges().any(|(a, b)| (a..=b).contains(&code));
            let inside = is_clear_text(&format!("a{c}b"));
            let alone = is_clear_text(&c.to_string());
            inside == refused || alone == (refused || *c == ' ')
        })
        .map(|c| c.escape_unicode().to_string())
        .collect();
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn s_da_02_1_no_token_for_an_approval_that_cannot_be_seen() {
    for c in range_ends() {
        for text in [
            c.to_string(),
            format!("approval-1{c}"),
            format!("{c}approval-1"),
        ] {
            let result = authorize(&changed(|s| grant(s).approval_ref = text.clone()));
            assert!(is_refused_as(&result, "DENIED"), "{text:?}: {result:?}");
        }
    }
}

#[test]
fn s_da_02_11_issuer_equal_to_subject_but_for_hidden_characters_denied() {
    for c in range_ends() {
        for issuer in [
            format!("agent-x{c}"),
            format!("{c}agent-x"),
            format!("agent{c}-x"),
        ] {
            let decision = evaluate_core(&changed(|s| grant(s).issuer = issuer.clone()));
            assert_eq!(kind(&decision), "DENIED", "{issuer:?}");
            let reason = &rationale(&decision).reason;
            assert!(
                reason.contains("issuer and subject"),
                "{issuer:?}: {reason}"
            );
        }
    }
}

#[test]
fn s_da_02_1_names_in_other_scripts_allowed() {
    for name in [
        "\u{6838}\u{51c6}\u{8005}",                   // Chinese
        "\u{627f}\u{8a8d}\u{3057}\u{305f}\u{30ab}",   // Japanese
        "\u{c2b9}\u{c778}\u{c790}",                   // Korean
        "\u{e1c}\u{e39}\u{e49}\u{e2d}\u{e19}\u{e38}", // Thai, with combining marks
        "Ren\u{e9}",
        "\u{1f600}",
    ] {
        assert!(is_clear_text(name), "{name}");
        let snapshot = changed(|s| {
            let grant = grant(s);
            for text in [
                &mut grant.grant_id,
                &mut grant.issuer,
                &mut grant.resource,
                &mut grant.target,
                &mut grant.approval_ref,
            ] {
                *text = name.to_owned();
            }
            agree_with_grant(s);
        });
        assert!(
            matches!(authorize(&snapshot), Authorization::Authorized { .. }),
            "{name}: {:?}",
            evaluate_core(&snapshot)
        );
    }
}

/// Heads are compared as they are: no trimming and no folding on either side.
#[test]
fn s_da_02_10_heads_are_compared_exactly() {
    const LETTERS: &str = "abcdefabcdefabcdefabcdefabcdefabcdefabcd";
    let spelled = [
        format!(" {LETTERS}"),
        format!("{LETTERS} "),
        format!(" {LETTERS} "),
        LETTERS.to_uppercase(),
        LETTERS[..39].to_owned(),
    ];
    assert!(is_allowed(|s| set_every_head(s, Some(LETTERS))));
    for other in spelled {
        let blocked = |change: &dyn Fn(&mut RequestSnapshot), place: &str| {
            let decision = evaluate_core(&changed(|s| {
                set_every_head(s, Some(LETTERS));
                change(s);
            }));
            assert_eq!(kind(&decision), "BLOCKED", "{place} {other:?}");
        };
        blocked(&|s| s.request.head_sha = Some(other.clone()), "request");
        blocked(&|s| platform(s).head_sha = Some(other.clone()), "platform");
        // The gates agree with the request, but the platform has moved on.
        let all_but_platform = |s: &mut RequestSnapshot| {
            set_every_head(s, Some(&other));
            platform(s).head_sha = Some(LETTERS.to_owned());
        };
        blocked(&all_but_platform, "all but the platform");
        for name in GATES {
            blocked(&|s| gate(s, name).head_sha = Some(other.clone()), name);
        }
    }
}
