//! Pure decision rule, and the only way to turn an allowed decision into a token.
use super::contracts::{
    is_blank, is_clear_text, is_hash, known_head, plain_name, utc_instant, Action,
    AuthorityRequest, Authorization, AuthorizedOperation, Decision, GateState, Grant, GrantMode,
    GrantStatus, PolicyStatus, Rationale, Refusal, RemoteState, RequestSnapshot, RequiredEvidence,
    AUDIT_DIGEST_PLACEHOLDER,
};
use super::diff_scope::{classify_diff, DiffScopeVerdict};

/// Marks evidence that could not be used. The audit rules look for this exact spelling.
const MISSING: &str = "missing:";

/// What an `ALLOWED` decision rests on besides the platform gates.
const BASIS: [&str; 5] = ["grant", "identity", "certification", "clock", "policy"];

/// Versions are signed 64-bit integers wherever they are written down.
const LARGEST_VERSION: u64 = i64::MAX as u64;

/// In rising order: the most severe finding decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Severity {
    Wait,
    Block,
    Deny,
}

/// Everything that speaks against the request. Texts are fixed, or name a gate or field;
/// nothing that was requested or approved is copied.
#[derive(Default)]
struct Findings {
    reasons: Vec<(Severity, String)>,
    missing: Vec<String>,
}

impl Findings {
    fn require(&mut self, holds: bool, otherwise: Severity, reason: &str) {
        if !holds {
            self.reasons.push((otherwise, reason.to_owned()));
        }
    }

    fn missing(&mut self, severity: Severity, name: &str) {
        self.require(false, severity, &format!("{name} evidence is missing"));
        self.missing.push(format!("{MISSING}{name}"));
    }

    fn decide(self, gates: &[RequiredEvidence]) -> Decision {
        let Some(worst) = self.reasons.iter().map(|(severity, _)| *severity).max() else {
            let basis = BASIS.into_iter().chain(gates.iter().map(|g| g.name));
            return Decision::Allowed(Rationale {
                reason: "all mandatory evidence passed".to_owned(),
                evidence_refs: basis.map(str::to_owned).collect(),
            });
        };
        let decisive = self.reasons.into_iter().filter(|(s, _)| *s == worst);
        let reasons: Vec<String> = decisive.map(|(_, reason)| reason).collect();
        let rationale = Rationale {
            reason: reasons.join("; "),
            evidence_refs: self.missing,
        };
        match worst {
            Severity::Deny => Decision::Denied(rationale),
            Severity::Block => Decision::Blocked(rationale),
            Severity::Wait => Decision::Wait(rationale),
        }
    }
}

/// Decides from the snapshot alone. The state of the remote is left to [`authorize`].
pub fn evaluate_core(snapshot: &RequestSnapshot) -> Decision {
    if let Action::Forbidden(_) = snapshot.request.action {
        return Decision::Denied(Rationale {
            reason: format!("forbidden action: {}", snapshot.request.action.as_str()),
            evidence_refs: Vec::new(),
        });
    }
    let mut findings = Findings::default();
    check_request(&mut findings, &snapshot.request);
    match &snapshot.grant {
        Some(grant) => check_grant(&mut findings, snapshot, grant),
        None => {
            findings.require(
                false,
                Severity::Deny,
                "no active grant (default-deny); 本地 JSON 不構成 grant",
            );
            findings.missing.push(format!("{MISSING}grant"));
        }
    }
    check_time(&mut findings, snapshot);
    check_identity(&mut findings, snapshot);
    check_certification(&mut findings, snapshot);
    check_policy(&mut findings, snapshot);
    if snapshot.request.action == Action::PrMerge {
        check_merge_scope(&mut findings, snapshot);
    }
    if snapshot.platform.is_none() {
        findings.missing(Severity::Block, "platform");
    }
    let gates = snapshot.required_evidence();
    check_gates(&mut findings, &gates);
    findings.decide(&gates)
}

fn check_text(findings: &mut Findings, owner: &str, field: &str, text: &str) {
    let reason = format!("{owner} {field} is blank or holds invisible characters");
    findings.require(is_clear_text(text), Severity::Deny, &reason);
}

fn check_request(findings: &mut Findings, request: &AuthorityRequest) {
    for (field, text) in [
        ("subject", &request.subject),
        ("resource", &request.resource),
        ("target", &request.target),
    ] {
        check_text(findings, "request", field, text);
    }
}

fn check_grant(findings: &mut Findings, snapshot: &RequestSnapshot, grant: &Grant) {
    let request = &snapshot.request;
    for (field, granted, requested) in [
        ("subject", &grant.subject, request.subject.as_str()),
        ("action", &grant.action, request.action.as_str()),
        ("resource", &grant.resource, &request.resource),
        ("target", &grant.target, &request.target),
    ] {
        let mismatch = format!("grant {field} does not match the request");
        findings.require(granted == requested, Severity::Deny, &mismatch);
        let wildcard = format!("grant {field} holds a wildcard, which matches nothing");
        findings.require(!granted.contains('*'), Severity::Deny, &wildcard);
    }
    for (field, text) in [
        ("grant_id", &grant.grant_id),
        ("issuer", &grant.issuer),
        ("subject", &grant.subject),
        ("action", &grant.action),
        ("resource", &grant.resource),
        ("target", &grant.target),
        ("approval_ref", &grant.approval_ref),
    ] {
        check_text(findings, "grant", field, text);
    }
    findings.require(
        (1..=LARGEST_VERSION).contains(&grant.version),
        Severity::Deny,
        "grant version is not valid",
    );
    let status = match grant.status {
        GrantStatus::Active => None,
        GrantStatus::Revoked => Some("grant is revoked"),
        GrantStatus::Draft => Some("grant is a draft"),
    };
    findings.require(status.is_none(), Severity::Deny, status.unwrap_or_default());
    findings.require(
        grant.mode == GrantMode::A4,
        Severity::Deny,
        "grant mode cannot be used; only A4 can",
    );
    findings.require(
        plain_name(&grant.issuer) != plain_name(&grant.subject),
        Severity::Deny,
        "grant issuer and subject are the same",
    );
    let placeholder = [&grant.policy_digest, &grant.loop_fingerprint]
        .iter()
        .any(|hash| *hash == AUDIT_DIGEST_PLACEHOLDER);
    findings.require(
        !placeholder,
        Severity::Deny,
        "grant holds a placeholder instead of a digest",
    );
}

/// A grant is valid from `valid_from` on and no longer at `expires_at`.
fn check_time(findings: &mut Findings, snapshot: &RequestSnapshot) {
    let now = snapshot.now.as_deref().and_then(utc_instant);
    if now.is_none() {
        findings.missing(Severity::Deny, "clock");
    }
    let Some(grant) = &snapshot.grant else {
        return;
    };
    let window = utc_instant(&grant.valid_from).zip(utc_instant(&grant.expires_at));
    findings.require(
        window.is_some(),
        Severity::Deny,
        "grant validity cannot be read",
    );
    if let (Some(now), Some((from, until))) = (now, window) {
        findings.require(from <= now, Severity::Deny, "grant is not valid yet");
        findings.require(now < until, Severity::Deny, "grant has expired");
    }
}

fn check_identity(findings: &mut Findings, snapshot: &RequestSnapshot) {
    let Some(identity) = &snapshot.identity else {
        return findings.missing(Severity::Deny, "identity");
    };
    findings.require(
        identity.verified_issuer,
        Severity::Deny,
        "issuer is not verified",
    );
    findings.require(
        identity.verified_approval,
        Severity::Deny,
        "approval is not verified",
    );
}

fn check_certification(findings: &mut Findings, snapshot: &RequestSnapshot) {
    let Some(certification) = &snapshot.certification else {
        return findings.missing(Severity::Deny, "certification");
    };
    for (holds, reason) in [
        (certification.valid_certificate, "certificate is not valid"),
        (
            certification.loop_fingerprint_match,
            "certified loop fingerprint does not match",
        ),
        (
            certification.policy_digest_match,
            "certified policy digest does not match",
        ),
    ] {
        findings.require(holds, Severity::Block, reason);
    }
}

fn check_policy(findings: &mut Findings, snapshot: &RequestSnapshot) {
    let is_real = |hash: &str| is_hash(hash) && hash != AUDIT_DIGEST_PLACEHOLDER;
    let usable = |p: &&PolicyStatus| is_real(&p.policy_digest) && is_real(&p.loop_fingerprint);
    let Some(policy) = snapshot.policy.as_ref().filter(usable) else {
        return findings.missing(Severity::Deny, "policy");
    };
    findings.require(
        policy.dispatch_enabled,
        Severity::Deny,
        "dispatch is disabled",
    );
    findings.require(policy.budget_available, Severity::Deny, "budget is used up");
    let Some(grant) = &snapshot.grant else {
        return;
    };
    findings.require(
        grant.policy_digest == policy.policy_digest,
        Severity::Block,
        "grant policy digest differs from the running policy",
    );
    findings.require(
        grant.loop_fingerprint == policy.loop_fingerprint,
        Severity::Block,
        "grant loop fingerprint differs from the running policy",
    );
}

/// What a merge needs besides the gates: the two lists of paths to compare, the heads, and
/// the branch the pull request really goes to.
fn check_merge_scope(findings: &mut Findings, snapshot: &RequestSnapshot) {
    if let Some(policy) = &snapshot.policy {
        if policy.protected_paths.iter().all(|entry| is_blank(entry)) {
            findings.missing(Severity::Deny, "protected_paths");
        }
    }
    if known_head(&snapshot.request.head_sha).is_none() {
        findings.missing(Severity::Block, "request_head");
    }
    let Some(platform) = &snapshot.platform else {
        return;
    };
    if known_head(&platform.head_sha).is_none() {
        findings.missing(Severity::Block, "platform_head");
    }
    // An empty list, or one with a blank entry, does not tell what changes.
    let diff = platform.diff_paths.as_deref().unwrap_or_default();
    if diff.is_empty() || diff.iter().any(|path| is_blank(path)) {
        findings.missing(Severity::Deny, "diff_paths");
    }
    let protected = snapshot
        .policy
        .as_ref()
        .map(|p| p.protected_paths.as_slice());
    let out_of_scope = match classify_diff(diff, protected.unwrap_or_default()) {
        DiffScopeVerdict::Ordinary => None,
        DiffScopeVerdict::GateWeakening { .. } => Some("gate-weakening diff; protected path hit"),
        DiffScopeVerdict::OutsideProductFolders { .. } => {
            Some("diff leaves the product folders; the Owner merges it")
        }
    };
    if let Some(reason) = out_of_scope {
        findings.require(false, Severity::Deny, reason);
    }
    match &platform.target {
        None => findings.missing(Severity::Block, "base_branch"),
        Some(base) => findings.require(
            *base == snapshot.request.target,
            Severity::Deny,
            "base branch of the pull request is not the requested target",
        ),
    }
}

/// An empty list means that nothing was defined, not that everything passed.
fn check_gates(findings: &mut Findings, gates: &[RequiredEvidence]) {
    findings.require(
        !gates.is_empty(),
        Severity::Block,
        "no required evidence is defined for the action",
    );
    for gate in gates {
        let name = gate.name;
        match gate.state {
            GateState::Unknown => findings.missing(Severity::Block, name),
            GateState::Failed => {
                findings.require(false, Severity::Block, &format!("{name} did not pass"));
            }
            GateState::Passed | GateState::Pending => findings.require(
                gate.revision_matches,
                Severity::Block,
                &format!("{name} is not bound to the requested head"),
            ),
        }
        findings.require(
            gate.state != GateState::Pending,
            Severity::Wait,
            &format!("checks pending: {name}"),
        );
    }
}

/// The only function that hands out a token. It always decides first, then checks that
/// the remote has not applied the operation yet.
pub fn authorize(snapshot: &RequestSnapshot) -> Authorization {
    let rationale = match evaluate_core(snapshot) {
        Decision::Allowed(r) => r,
        Decision::Denied(r) => return Authorization::Refused(Refusal::Denied(r)),
        Decision::Wait(r) => return Authorization::Refused(Refusal::Wait(r)),
        Decision::Blocked(r) => return Authorization::Refused(Refusal::Blocked(r)),
        Decision::Reconcile(r) => return Authorization::NeedsReconcile(r),
    };
    if !matches!(&snapshot.platform, Some(p) if p.remote == RemoteState::NotApplied) {
        return Authorization::NeedsReconcile(rationale);
    }
    let operation = snapshot
        .grant
        .as_ref()
        .and_then(|g| AuthorizedOperation::for_allowed_request(&snapshot.request, g.version));
    match operation {
        Some(operation) => Authorization::Authorized {
            operation,
            rationale,
        },
        None => Authorization::Refused(Refusal::Blocked(Rationale {
            reason: "operation fields are missing".to_owned(),
            evidence_refs: vec!["missing:operation_fields".to_owned()],
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No action reaches this today: those without evidence are refused before.
    #[test]
    fn s_da_02_1_empty_evidence_list_blocks() {
        let mut findings = Findings::default();
        check_gates(&mut findings, &[]);
        assert!(matches!(findings.decide(&[]), Decision::Blocked(_)));
    }
}
