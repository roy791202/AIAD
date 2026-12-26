//! Grant and audit contracts. The two baseline schemas are not in the repository, so
//! their rules are written out here.
mod support;

use eluslot_authority::core::contracts::*;
use serde_json::{json, Value};
use support::{qualified_merge_snapshot, HEAD};

const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const SECRET: &str = "ghp_sample_secret";

type Fields = Vec<(String, FieldValue)>;

fn field_value(value: &Value) -> FieldValue {
    match value {
        Value::Null => FieldValue::Null,
        Value::Bool(b) => FieldValue::Bool(*b),
        Value::Number(n) => n.as_i64().map_or(FieldValue::Other, FieldValue::Integer),
        Value::String(s) => FieldValue::Text(s.clone()),
        Value::Array(items) => FieldValue::List(items.iter().map(field_value).collect()),
        Value::Object(_) => FieldValue::Object(fields(value)),
    }
}

fn fields(object: &Value) -> Fields {
    let entries = object.as_object().expect("an object").iter();
    entries.map(|(k, v)| (k.clone(), field_value(v))).collect()
}

fn grant_json() -> Value {
    json!({
        "grant_id": "grant-1",
        "issuer": "owner",
        "subject": "agent-x",
        "action": "pr.merge",
        "resource": "example/repo",
        "target": "develop",
        "approval_ref": "approval-1",
        "version": 1,
        "mode": "A4",
        "status": "active",
        "valid_from": "2026-12-01T00:00:00Z",
        "expires_at": "2026-12-31T00:00:00Z",
        "loop_fingerprint": HASH,
        "policy_digest": HASH,
    })
}

fn audit_json() -> Value {
    json!({
        "decision_id": "decision-1",
        "subject": "agent-x",
        "action": "pr.merge",
        "resource": "example/repo",
        "target": "develop",
        "reason": "no active grant (default-deny)",
        "operation_key": "K",
        "time": "2026-12-15T00:00:00Z",
        "decision": "DENIED",
        "grant_id": null,
        "grant_version": null,
        "evidence_refs": ["missing:grant"],
        "head_sha": HEAD,
        "policy_digest": HASH,
        "loop_fingerprint": HASH,
        "external_operation_id": null,
    })
}

fn with(mut object: Value, name: &str, value: Value) -> Value {
    object[name] = value;
    object
}

fn without(mut object: Value, name: &str) -> Value {
    object.as_object_mut().unwrap().remove(name).unwrap();
    object
}

fn names(object: &Value) -> Vec<String> {
    object.as_object().unwrap().keys().cloned().collect()
}

fn parse_grant(object: &Value) -> Result<Grant, ContractError> {
    Grant::from_fields(&fields(object))
}

fn parse_audit(object: &Value) -> Result<AuditEvent, ContractError> {
    AuditEvent::from_fields(&fields(object))
}

fn grant_error(object: Value) -> Option<ContractError> {
    parse_grant(&object).err()
}

fn audit_error(object: Value) -> Option<ContractError> {
    parse_audit(&object).err()
}

fn missing(name: &str) -> Option<ContractError> {
    Some(ContractError::Missing(name.into()))
}

fn unknown(name: &str) -> Option<ContractError> {
    Some(ContractError::Unknown(name.into()))
}

fn invalid(name: &str) -> Option<ContractError> {
    Some(ContractError::Invalid(name.into()))
}

/// The five rows of the outline, then the same defects on every field.
#[test]
fn s_da_01_3_contract_validation_rejects_malformed() {
    let (grant, audit) = (grant_json, audit_json);
    assert_eq!(
        grant_error(without(grant(), "loop_fingerprint")),
        missing("loop_fingerprint")
    );
    assert_eq!(
        grant_error(with(grant(), "loop_fingerprint", json!("not-a-hash"))),
        invalid("loop_fingerprint")
    );
    assert_eq!(
        grant_error(with(grant(), "extra", json!(1))),
        unknown("extra")
    );
    assert_eq!(
        audit_error(without(audit(), "operation_key")),
        missing("operation_key")
    );
    assert_eq!(
        audit_error(with(audit(), "token", json!(SECRET))),
        unknown("token")
    );

    for name in names(&grant()) {
        assert_eq!(grant_error(without(grant(), &name)), missing(&name));
    }
    for name in names(&audit()) {
        assert_eq!(audit_error(without(audit(), &name)), missing(&name));
    }
    for name in ["token", "secret", "Issuer", "issuer ", ""] {
        assert_eq!(grant_error(with(grant(), name, json!(null))), unknown(name));
        assert_eq!(audit_error(with(audit(), name, json!(null))), unknown(name));
    }
}

#[test]
fn s_da_01_3_duplicate_fields_are_rejected() {
    for name in names(&grant_json()) {
        let mut twice = fields(&grant_json());
        twice.extend(twice.iter().find(|(n, _)| *n == name).cloned());
        assert_eq!(
            Grant::from_fields(&twice),
            Err(ContractError::Duplicate(name))
        );
    }
    for name in names(&audit_json()) {
        let mut twice = fields(&audit_json());
        twice.extend(twice.iter().find(|(n, _)| *n == name).cloned());
        assert_eq!(
            AuditEvent::from_fields(&twice),
            Err(ContractError::Duplicate(name))
        );
    }
}

#[test]
fn s_da_01_3_wrong_types_and_values_are_rejected() {
    let never = [json!(true), json!({"a": 1}), json!(1.5), json!(-1)];
    for name in names(&grant_json()) {
        for value in never.iter().chain(&[json!(null), json!(""), json!([])]) {
            let bad = with(grant_json(), &name, value.clone());
            assert_eq!(grant_error(bad), invalid(&name), "{value}");
        }
    }
    for name in names(&audit_json()) {
        for value in &never {
            let bad = with(audit_json(), &name, value.clone());
            assert_eq!(audit_error(bad), invalid(&name), "{value}");
        }
    }
    let nullable = [
        "grant_id",
        "grant_version",
        "head_sha",
        "external_operation_id",
    ];
    for name in names(&audit_json()) {
        let error = audit_error(with(audit_json(), &name, json!(null)));
        if nullable.contains(&name.as_str()) {
            assert_eq!(error, None);
        } else {
            assert_eq!(error, invalid(&name));
            assert_eq!(
                audit_error(with(audit_json(), &name, json!(""))),
                invalid(&name)
            );
        }
    }
    for (name, value) in [
        ("version", json!(0)),
        ("version", json!("1")),
        ("version", json!(u64::MAX)),
        ("mode", json!("A2")),
        ("mode", json!("a4")),
        ("status", json!("Active")),
        ("status", json!("expired")),
    ] {
        assert_eq!(grant_error(with(grant_json(), name, value)), invalid(name));
    }
    for (name, value) in [
        ("decision", json!("allowed")),
        ("decision", json!("COMPLETE_AND_TRIGGER")),
        ("grant_version", json!("1")),
        ("evidence_refs", json!("missing:grant")),
        ("evidence_refs", json!(["ci", ""])),
        ("evidence_refs", json!(["ci", 1])),
    ] {
        assert_eq!(audit_error(with(audit_json(), name, value)), invalid(name));
    }
}

#[test]
fn s_da_01_3_hashes_are_64_lowercase_hex_digits() {
    let bad = [
        HASH.to_uppercase(),
        HASH[1..].to_owned(),
        format!("{HASH}0"),
        format!("{HASH}\n"),
        format!(" {}", &HASH[1..]),
        format!("g{}", &HASH[1..]),
        format!("é{}", &HASH[2..]),
    ];
    for name in ["loop_fingerprint", "policy_digest"] {
        for hash in &bad {
            assert_eq!(
                grant_error(with(grant_json(), name, json!(hash))),
                invalid(name)
            );
            assert_eq!(
                audit_error(with(audit_json(), name, json!(hash))),
                invalid(name)
            );
        }
    }
}

#[test]
fn s_da_01_3_times_are_rfc_3339_in_utc() {
    for time in [
        "2026-12-01T00:00:00+08:00",
        "2026-12-01T00:00:00+00:00",
        "2026-12-01T00:00:00",
        "2026-12-01 00:00:00Z",
        "2026-12-01t00:00:00z",
        "2026-12-01",
        "2026-1-01T00:00:00Z",
        "2026-00-01T00:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-12-00T00:00:00Z",
        "2026-04-31T00:00:00Z",
        "2026-02-29T00:00:00Z",
        "1900-02-29T00:00:00Z",
        "2026-12-01T24:00:00Z",
        "2026-12-01T00:60:00Z",
        "2026-12-01T00:00:60Z",
        "2026-12-01T00:00:00.Z",
        "2026-12-01T00:00:00.1aZ",
        "2026-12-01T00:00:00ZZ",
        " 2026-12-01T00:00:00Z",
        "2026-12-01T00:00:0éZ",
    ] {
        for name in ["valid_from", "expires_at"] {
            let bad = with(grant_json(), name, json!(time));
            assert_eq!(grant_error(bad), invalid(name), "{time}");
        }
        let bad = with(audit_json(), "time", json!(time));
        assert_eq!(audit_error(bad), invalid("time"), "{time}");
    }
    for time in [
        "2026-12-01T23:59:59Z",
        "2026-12-01T00:00:00.123456789Z",
        "2028-02-29T00:00:00Z",
        "2000-02-29T00:00:00Z",
        "2016-12-31T23:59:60Z",
    ] {
        assert_eq!(audit_error(with(audit_json(), "time", json!(time))), None);
    }
}

#[test]
fn s_da_01_3_valid_grant_is_read_field_by_field() {
    let grant = parse_grant(&grant_json()).expect("a valid grant");
    let expected = Grant {
        grant_id: "grant-1".into(),
        issuer: "owner".into(),
        subject: "agent-x".into(),
        action: "pr.merge".into(),
        resource: "example/repo".into(),
        target: "develop".into(),
        approval_ref: "approval-1".into(),
        version: 1,
        mode: GrantMode::A4,
        status: GrantStatus::Active,
        valid_from: "2026-12-01T00:00:00Z".into(),
        expires_at: "2026-12-31T00:00:00Z".into(),
        loop_fingerprint: HASH.into(),
        policy_digest: HASH.into(),
    };
    assert_eq!(grant, expected);
    for (text, mode) in [("A3", GrantMode::A3), ("A5", GrantMode::A5)] {
        let other = parse_grant(&with(grant_json(), "mode", json!(text)));
        assert_eq!(other.unwrap().mode, mode);
    }
    for (text, status) in [
        ("draft", GrantStatus::Draft),
        ("revoked", GrantStatus::Revoked),
    ] {
        let other = parse_grant(&with(grant_json(), "status", json!(text)));
        assert_eq!(other.unwrap().status, status);
    }
}

#[test]
fn s_da_01_3_audit_fields_round_trip() {
    let full = json!({
        "grant_id": "grant-1",
        "grant_version": 3,
        "external_operation_id": "merge-9",
        "evidence_refs": [],
    });
    for decision in ["ALLOWED", "DENIED", "WAIT", "BLOCKED", "RECONCILE"] {
        let mut object = with(audit_json(), "decision", json!(decision));
        for name in names(&full) {
            object[name.as_str()] = full[name.as_str()].clone();
        }
        let event = parse_audit(&object).expect("a valid event");
        let written = event.to_fields();
        assert_eq!(AuditEvent::from_fields(&written), Ok(event));
        let mut sorted = written;
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(sorted, fields(&object));
    }
    let event = parse_audit(&audit_json()).unwrap();
    assert_eq!(AuditEvent::from_fields(&event.to_fields()), Ok(event));
}

#[test]
fn s_da_01_3_errors_never_carry_a_value() {
    let bad_values = [json!(SECRET), json!([SECRET, 1]), json!({ SECRET: SECRET })];
    for value in &bad_values {
        for name in names(&grant_json()) {
            if let Some(error) = grant_error(with(grant_json(), &name, value.clone())) {
                assert_eq!(Some(error), invalid(&name));
            }
        }
        for name in names(&audit_json()) {
            if let Some(error) = audit_error(with(audit_json(), &name, value.clone())) {
                assert_eq!(Some(error), invalid(&name));
            }
        }
        let error = audit_error(with(audit_json(), "token", value.clone()));
        assert!(!format!("{error:?}").contains(SECRET));
    }
}

type Decide = fn(Rationale) -> Decision;

fn event(decision: Decide, evidence_refs: &[&str]) -> AuditEvent {
    let mut event = parse_audit(&audit_json()).expect("a valid event");
    event.decision = decision(Rationale {
        reason: "sample".into(),
        evidence_refs: evidence_refs.iter().map(|r| r.to_string()).collect(),
    });
    event
}

type Change = fn(&mut AuditEvent);

/// Accepted by `validate` and, once written out, by `from_fields`.
fn is_accepted(event: &AuditEvent) -> bool {
    let read_back = AuditEvent::from_fields(&event.to_fields());
    assert_eq!(event.validate().is_ok(), read_back.is_ok(), "{event:?}");
    event.validate().is_ok()
}

#[test]
fn s_da_01_2_audit_placeholder_only_denied_or_blocked() {
    let placeholders: [(&str, Change); 4] = [
        ("missing:clock", |e| e.time = AUDIT_TIME_PLACEHOLDER.into()),
        ("missing:clock", |e| {
            e.time = "1970-01-01T00:00:00.000Z".into()
        }),
        ("missing:policy", |e| {
            e.policy_digest = AUDIT_DIGEST_PLACEHOLDER.into()
        }),
        ("missing:policy", |e| {
            e.loop_fingerprint = AUDIT_DIGEST_PLACEHOLDER.into()
        }),
    ];
    let decisions: [(Decide, bool); 5] = [
        (Decision::Allowed, false),
        (Decision::Denied, true),
        (Decision::Wait, false),
        (Decision::Blocked, true),
        (Decision::Reconcile, false),
    ];
    for (needed, change) in placeholders {
        for (decision, may_hold_placeholder) in decisions {
            let mut listed = event(decision, &["ci", needed]);
            change(&mut listed);
            assert_eq!(is_accepted(&listed), may_hold_placeholder, "{listed:?}");

            let other = ["missing:clock", "missing:policy"]
                .into_iter()
                .find(|r| *r != needed)
                .unwrap();
            for refs in [&[][..], &["missing:grant"], &[other]] {
                let mut unlisted = event(decision, refs);
                change(&mut unlisted);
                assert!(!is_accepted(&unlisted), "{unlisted:?}");
            }
        }
    }
}

#[test]
fn s_da_01_2_allowed_with_missing_evidence_rejected() {
    for name in ["missing:grant", "missing:ci", "missing:", "missing:x y"] {
        assert!(!is_accepted(&event(Decision::Allowed, &["ci", name])));
        assert!(is_accepted(&event(Decision::Denied, &["ci", name])));
    }
    assert!(is_accepted(&event(Decision::Allowed, &["ci"])));
}

/// The spec only fixes `missing:<name>`. Any other spelling of it must not slip through,
/// and neither may characters that a reader of the audit cannot see.
#[test]
fn s_da_01_2_allowed_refuses_disguised_missing_evidence() {
    for disguised in [
        "MISSING:ci",
        "Missing:clock",
        " missing:ci",
        "missing:ci ",
        "missing :ci",
        "missing",
        "missing\u{ff1a}ci",
        "\tmissing:x",
        "\u{feff}missing:ci",
        "\u{a0}missing:ci",
        "\u{3000}missing:ci",
        "mis\u{200b}sing:ci",
        "mis\u{ad}sing:ci",
        "\u{202e}ic:gnissim",
        "ci\u{0}",
        "ci\nmissing:x",
        "ci\u{85}",
        "ci\u{2028}x",
        "ci\u{fe0f}",
        "ci\u{e0041}",
        " ",
    ] {
        let refused = event(Decision::Allowed, &["ci", disguised]);
        assert_eq!(
            refused.validate().err(),
            invalid("evidence_refs"),
            "{disguised:?}"
        );
        assert!(!is_accepted(&refused));
    }
    for plain in [
        "ci",
        "review: passed by 2",
        "head:1111",
        "證據:通過",
        "not missing",
    ] {
        assert!(is_accepted(&event(Decision::Allowed, &[plain])), "{plain}");
    }
}

#[test]
fn s_da_01_2_validate_checks_every_field_of_a_built_event() {
    let changes: [(&str, Change); 11] = [
        ("decision_id", |e| e.decision_id.clear()),
        ("subject", |e| e.subject.clear()),
        ("action", |e| e.action.clear()),
        ("resource", |e| e.resource.clear()),
        ("target", |e| e.target.clear()),
        ("time", |e| e.time = "yesterday".into()),
        ("policy_digest", |e| e.policy_digest.clear()),
        ("loop_fingerprint", |e| e.loop_fingerprint = "A".repeat(64)),
        ("grant_version", |e| e.grant_version = Some(u64::MAX)),
        ("evidence_refs", |e| {
            e.decision = Decision::Denied(Rationale {
                reason: "sample".into(),
                evidence_refs: vec![String::new()],
            })
        }),
        ("reason", |e| {
            e.decision = Decision::Denied(Rationale {
                reason: String::new(),
                evidence_refs: Vec::new(),
            })
        }),
    ];
    for (name, change) in changes {
        let mut event = event(Decision::Denied, &[]);
        assert_eq!(event.validate(), Ok(()));
        change(&mut event);
        assert_eq!(event.validate().err(), invalid(name));
        assert!(!is_accepted(&event));
    }
}

type RequestChange = fn(&mut AuthorityRequest);

#[test]
fn s_da_05_2_operation_key_is_unambiguous() {
    let base = || qualified_merge_snapshot().request;
    let changes: [RequestChange; 15] = [
        |_| {},
        |r| r.action = Action::Forbidden(ForbiddenAction::SelfGrant),
        |r| r.action = Action::Forbidden(ForbiddenAction::ForcePush),
        |r| r.resource = "example/other".into(),
        |r| r.target = "main".into(),
        |r| r.pr_number = Some(8),
        |r| r.pr_number = None,
        |r| r.head_sha = Some("2".repeat(40)),
        |r| r.head_sha = None,
        |r| r.head_sha = Some(String::new()),
        |r| r.head_sha = Some("-".into()),
        // Text that moves a boundary, or imitates one.
        |r| (r.resource, r.target) = ("a:b".into(), "c".into()),
        |r| (r.resource, r.target) = ("a".into(), "b:c".into()),
        |r| (r.resource, r.target) = ("a1:b".into(), String::new()),
        |r| (r.resource, r.target) = ("a".into(), "1:b".into()),
    ];
    let keys: Vec<OperationKey> = changes
        .iter()
        .map(|change| {
            let mut request = base();
            change(&mut request);
            assert_eq!(
                OperationKey::for_request(&request),
                OperationKey::for_request(&request.clone())
            );
            OperationKey::for_request(&request)
        })
        .collect();
    for (i, key) in keys.iter().enumerate() {
        assert!(!key.as_str().is_empty());
        assert!(!keys[..i].contains(key), "{i} repeats {key:?}");
    }

    // The same operation asked for by someone else is still the same operation.
    let mut other_subject = base();
    other_subject.subject = "agent-y".into();
    assert_eq!(OperationKey::for_request(&other_subject), keys[0]);
}
