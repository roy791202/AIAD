//! Collect evidence, decide, audit.
use crate::core::contracts::{
    is_clear_text, AssetVersion, AuditEvent, AuthorityRequest, Decision, OperationKey, Rationale,
    RequestSnapshot, AUDIT_DIGEST_PLACEHOLDER, AUDIT_TIME_PLACEHOLDER,
};
use crate::core::evaluator::evaluate_core;
use crate::ports::{
    AuditStorePort, CertificationPort, ClockPort, IdentityPort, PlatformStatusPort, PolicyPort,
    PortError, RegistryPort,
};

/// What deciding needs. It holds no executor, so deciding cannot cause a remote effect.
pub struct EvaluatePorts<'a> {
    pub registry: &'a dyn RegistryPort,
    pub identity: &'a dyn IdentityPort,
    pub certification: &'a dyn CertificationPort,
    pub clock: &'a dyn ClockPort,
    pub policy: &'a dyn PolicyPort,
    pub platform: &'a dyn PlatformStatusPort,
    pub audit: &'a mut dyn AuditStorePort,
}

/// Decides once and records it once. Never allows what could not be recorded.
pub fn evaluate(ports: &mut EvaluatePorts<'_>, request: &AuthorityRequest) -> Decision {
    let snapshot = collect_snapshot(ports, request);
    let suspicious = credential_like_fields(request);
    if !suspicious.is_empty() {
        return deny_withheld(ports, &snapshot, &suspicious);
    }
    let decision = evaluate_core(&snapshot);
    match (append_audit(ports, &snapshot, &decision, None), decision) {
        (Err(_), Decision::Allowed(_)) => Decision::Blocked(Rationale {
            reason: "the audit record could not be written".to_owned(),
            evidence_refs: vec!["missing:audit".to_owned()],
        }),
        (_, decision) => decision,
    }
}

/// Denies a request whose text cannot be recorded. The event says nothing of the text, so
/// the answer names the event: that is how the caller can tell which request it was.
fn deny_withheld(
    ports: &mut EvaluatePorts<'_>,
    snapshot: &RequestSnapshot,
    suspicious: &[&str],
) -> Decision {
    let denied = |id: Option<&str>| {
        let fields = suspicious.iter().map(|field| format!("withheld:{field}"));
        Decision::Denied(Rationale {
            reason: "request text looks like a credential; none of it is recorded".to_owned(),
            evidence_refs: fields
                .chain(id.map(|id| format!("decision:{id}")))
                .collect(),
        })
    };
    let Ok(id) = ports.audit.next_decision_id() else {
        return denied(None);
    };
    let decision = denied(Some(&id));
    match append_event(ports, audit_event(snapshot, &decision, None, id)) {
        Ok(_) => decision,
        Err(_) => denied(None),
    }
}

/// Reads all the evidence anew; it neither decides nor records. Whatever a port cannot
/// answer is `None`, and the text of its error goes no further.
///
/// A request with text that looks like a credential is replaced by one without any text, and
/// neither the registry nor the platform is asked. Nothing can be allowed from that, so this
/// holds for executing and reconciling as well.
pub(in crate::app) fn collect_snapshot(
    ports: &EvaluatePorts<'_>,
    request: &AuthorityRequest,
) -> RequestSnapshot {
    if !credential_like_fields(request).is_empty() {
        let request = without_text(request);
        return RequestSnapshot {
            now: ports.clock.now_utc().ok(),
            policy: ports.policy.policy(&request).ok(),
            request,
            grant: None,
            identity: None,
            certification: None,
            platform: None,
        };
    }
    let policy = ports.policy.policy(request).ok();
    let platform = ports.platform.status(request).ok();
    let grant = ports.registry.grant(request).ok().flatten();
    let identity = grant.as_ref().map(|g| ports.identity.verify(g));
    let certification = grant.as_ref().map(|g| ports.certification.certification(g));
    RequestSnapshot {
        request: request.clone(),
        // Last, so that a grant that expires while the rest is read has expired.
        now: ports.clock.now_utc().ok(),
        grant,
        identity: identity.and_then(Result::ok),
        certification: certification.and_then(Result::ok),
        policy,
        platform,
    }
}

/// Records the decision made from the snapshot. The only place that fills in placeholders:
/// where the clock or the policy gave nothing usable, the event says so, and a `WAIT` or
/// `RECONCILE` is recorded as `BLOCKED`, because the format has no other way to keep it.
/// An `ALLOWED` is refused then. Returns the decision ID of the event.
pub(in crate::app) fn append_audit(
    ports: &mut EvaluatePorts<'_>,
    snapshot: &RequestSnapshot,
    decision: &Decision,
    external_operation_id: Option<&str>,
) -> Result<String, PortError> {
    let decision_id = ports.audit.next_decision_id()?;
    let event = audit_event(snapshot, decision, external_operation_id, decision_id);
    append_event(ports, event)
}

fn append_event(ports: &mut EvaluatePorts<'_>, event: AuditEvent) -> Result<String, PortError> {
    event
        .validate()
        .map_err(|_| PortError::Rejected("audit event is not valid".to_owned()))?;
    ports.audit.append(&event)?;
    Ok(event.decision_id)
}

fn audit_event(
    snapshot: &RequestSnapshot,
    decision: &Decision,
    external_operation_id: Option<&str>,
    decision_id: String,
) -> AuditEvent {
    let request = &snapshot.request;
    let grant = snapshot.grant.as_ref();
    let mut event = AuditEvent {
        decision_id,
        subject: recorded_name(&request.subject),
        action: request.action.as_str().to_owned(),
        resource: recorded_name(&request.resource),
        target: recorded_name(&request.target),
        decision: decision.clone(),
        operation_key: OperationKey::for_request(request),
        time: AUDIT_TIME_PLACEHOLDER.to_owned(),
        grant_id: grant.map(|g| g.grant_id.clone()),
        // A version that the format cannot hold must not cost the whole record.
        grant_version: grant
            .map(|g| g.version)
            .filter(|v| i64::try_from(*v).is_ok()),
        head_sha: request.head_sha.clone(),
        policy_digest: AUDIT_DIGEST_PLACEHOLDER.to_owned(),
        loop_fingerprint: AUDIT_DIGEST_PLACEHOLDER.to_owned(),
        external_operation_id: external_operation_id.map(str::to_owned),
    };
    let mut missing = Vec::new();
    let now = snapshot.now.as_deref();
    match now.filter(|now| is_real(&event, now, SAMPLE_HASH, SAMPLE_HASH)) {
        Some(now) => event.time = now.to_owned(),
        None => missing.push("missing:clock"),
    }
    let policy = snapshot.policy.as_ref();
    match policy.filter(|p| is_real(&event, SAMPLE_TIME, &p.policy_digest, &p.loop_fingerprint)) {
        Some(policy) => {
            event.policy_digest = policy.policy_digest.clone();
            event.loop_fingerprint = policy.loop_fingerprint.clone();
        }
        None => missing.push("missing:policy"),
    }
    if !missing.is_empty() {
        event.decision = with_missing(event.decision, &missing);
    }
    event
}

/// The format needs a text here. A request without one is still recorded.
fn recorded_name(text: &str) -> String {
    if text.is_empty() { "(blank)" } else { text }.to_owned()
}

fn with_missing(decision: Decision, missing: &[&str]) -> Decision {
    let add = |mut rationale: Rationale| {
        for name in missing {
            if !rationale.evidence_refs.iter().any(|r| r == name) {
                rationale.evidence_refs.push((*name).to_owned());
            }
        }
        rationale
    };
    match decision {
        Decision::Allowed(r) => Decision::Allowed(add(r)),
        Decision::Denied(r) => Decision::Denied(add(r)),
        Decision::Wait(r) | Decision::Blocked(r) | Decision::Reconcile(r) => {
            Decision::Blocked(add(r))
        }
    }
}

const SAMPLE_TIME: &str = "2000-01-01T00:00:00Z";
const SAMPLE_HASH: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

/// Whether the audit format takes these as real values for the event. It refuses a wrong
/// form, and a placeholder as well, because nothing is listed as missing here.
fn is_real(event: &AuditEvent, time: &str, policy_digest: &str, loop_fingerprint: &str) -> bool {
    let event = AuditEvent {
        time: time.to_owned(),
        policy_digest: policy_digest.to_owned(),
        loop_fingerprint: loop_fingerprint.to_owned(),
        decision: Decision::Denied(Rationale {
            reason: "sample".to_owned(),
            evidence_refs: Vec::new(),
        }),
        ..event.clone()
    };
    event.validate().is_ok()
}

// --- Text that looks like a credential -----------------------------------------------
//
// This compares with known shapes, and that has limits. It finds usual tokens, keys, logins
// and settings, long random text, and the same broken up or written in a common encoding. It
// cannot find a password that stands alone, a kind of token that looks like a plain name, or
// text that was encrypted or taken apart in an unusual way. So it is no promise that the
// audit holds no secret: whoever makes a request still must not put one into it.
//
// When in doubt it says yes. That costs a merge by hand, the other mistake a leak.

/// What stands in the audit for every text of such a request.
const WITHHELD: &str = "(withheld: looks like a credential)";

/// Longer texts are not looked through; no name is that long.
const LONGEST_TEXT: usize = 4096;

/// The request without its texts, whichever of them was at fault: a part of the credential
/// could be in the field beside it. The action and the pull request number stay.
fn without_text(request: &AuthorityRequest) -> AuthorityRequest {
    let withheld = || WITHHELD.to_owned();
    AuthorityRequest {
        subject: withheld(),
        action: request.action,
        resource: withheld(),
        target: withheld(),
        pr_number: request.pr_number,
        head_sha: request.head_sha.as_ref().map(|_| withheld()),
        asset: request.asset.as_ref().map(|_| AssetVersion {
            version: withheld(),
            digest: withheld(),
        }),
    }
}

/// Names of the fields that look like a credential; `combined` if only all of them in a row
/// do. Empty when the request can be recorded as it is.
fn credential_like_fields(request: &AuthorityRequest) -> Vec<&'static str> {
    let asset = request.asset.as_ref();
    // The last ones are for hashes, which look the same as some keys.
    let fields = [
        ("subject", Some(&request.subject), false),
        ("resource", Some(&request.resource), false),
        ("target", Some(&request.target), false),
        ("head_sha", request.head_sha.as_ref(), true),
        ("asset version", asset.map(|a| &a.version), true),
        ("asset digest", asset.map(|a| &a.digest), true),
    ];
    let filled = || {
        fields
            .iter()
            .filter_map(|(n, text, h)| Some((*n, (*text)?, *h)))
    };
    let mut found: Vec<_> = filled()
        .filter(|(_, text, holds_hash)| {
            text.len() > LONGEST_TEXT
                || readings(text)
                    .iter()
                    .any(|t| has_known_shape(t) || has_random_run(t, *holds_hash))
        })
        .map(|(name, ..)| name)
        .collect();
    if found.is_empty() {
        let row: String = filled().map(|(_, text, _)| text.as_str()).collect();
        if readings(&row).iter().any(|text| has_known_shape(text)) {
            found.push("combined");
        }
    }
    found
}

/// The text, and what it says once blanks, escapes and encodings are taken away, up to
/// three of them on top of each other.
fn readings(text: &str) -> Vec<String> {
    let mut found = vec![text.to_owned()];
    let mut start = 0;
    for _ in 0..3 {
        let end = found.len();
        for i in start..end {
            let text = found[i].clone();
            let encoded = (0..4).map(|skip| from_base64(&text, skip));
            let hex = (0..2).map(|skip| from_hex(&text, skip));
            for reading in [without_gaps(&text), unescaped(&text)]
                .into_iter()
                .chain(encoded)
                .chain(hex)
            {
                if !reading.is_empty() && !found.contains(&reading) {
                    found.push(reading);
                }
            }
        }
        start = end;
    }
    found
}

/// Without blanks, line breaks, quotes and what cannot be seen.
fn without_gaps(text: &str) -> String {
    let is_gap = |c: char| {
        matches!(c, '\'' | '"' | '`') || !(c.is_ascii_graphic() || is_clear_text(&c.to_string()))
    };
    text.chars().filter(|c| !is_gap(*c)).collect()
}

/// `%5F`, `\x5f`, `\u005f`, `&#95;` and `&#x5f;` as the letter they stand for, wide letters
/// as normal ones, and no other backslash.
fn unescaped(text: &str) -> String {
    let mut read = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let escape = match c {
            '%' => number(after, 2, 16),
            '\\' if after.starts_with('x') => number(&after[1..], 2, 16),
            '\\' if after.starts_with('u') => number(&after[1..], 4, 16),
            '&' if after.starts_with("#x") || after.starts_with("#X") => entity(&after[2..], 16),
            '&' if after.starts_with('#') => entity(&after[1..], 10),
            _ => None,
        };
        if let Some((letter, after)) = escape {
            read.push(letter);
            rest = after;
            continue;
        }
        match c {
            '\\' => {}
            '\u{ff01}'..='\u{ff5e}' => read.extend(char::from_u32(u32::from(c) - 0xfee0)),
            _ => read.push(c),
        }
        rest = after;
    }
    read
}

/// The character with the number in the first `digits` letters, and the text behind them.
fn number(text: &str, digits: usize, radix: u32) -> Option<(char, &str)> {
    let digits = text.get(..digits)?;
    let is_number = digits.chars().all(|c| c.is_digit(radix));
    let code = u32::from_str_radix(digits, radix)
        .ok()
        .filter(|_| is_number)?;
    Some((char::from_u32(code)?, &text[digits.len()..]))
}

/// As [`number`], up to the `;` that ends it.
fn entity(text: &str, radix: u32) -> Option<(char, &str)> {
    let (letter, after) = number(text, text.find(';')?, radix)?;
    Some((letter, &after[1..]))
}

/// What the runs of base64 say when the first `skip` letters of each belong to something
/// else, such as the folder in front.
fn from_base64(text: &str, skip: usize) -> String {
    let value = |b: u8| match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    decoded(text, skip, 6, value)
}

fn from_hex(text: &str, skip: usize) -> String {
    let value = |b: u8| {
        char::from(b)
            .to_digit(16)
            .and_then(|v| u8::try_from(v).ok())
    };
    decoded(text, skip, 4, value)
}

/// Runs of at least eight letters that each stand for `bits` bits, as text. A byte that is
/// no ASCII becomes a character that matches nothing.
fn decoded(text: &str, skip: usize, bits: u32, value: impl Fn(u8) -> Option<u8>) -> String {
    let mut read = String::new();
    for run in text.as_bytes().split(|b| value(*b).is_none()) {
        if run.len() < skip + 8 {
            continue;
        }
        let (mut held, mut count) = (0u32, 0);
        for part in run[skip..].iter().filter_map(|b| value(*b)) {
            held = (held << bits | u32::from(part)) & 0xffff;
            count += bits;
            if count >= 8 {
                count -= 8;
                let byte = char::from((held >> count & 0xff) as u8);
                read.push(if byte.is_ascii() { byte } else { '\u{fffd}' });
            }
        }
        read.push(' ');
    }
    read
}

/// Prefixes of tokens in lower case, and how many letters and digits have to follow. The
/// ones with 1 are distinct enough to be found even when the rest was cut off.
const PREFIXES: [(&str, usize); 34] = [
    ("github_pat_", 1),
    ("ghp_", 1),
    ("gho_", 1),
    ("ghu_", 1),
    ("ghs_", 1),
    ("ghr_", 1),
    ("glpat-", 1),
    ("glptt-", 1),
    ("gldt-", 1),
    ("xoxa-", 1),
    ("xoxb-", 1),
    ("xoxe-", 1),
    ("xoxp-", 1),
    ("xoxr-", 1),
    ("xoxs-", 1),
    ("xapp-", 1),
    ("sk-ant-", 1),
    ("sk-proj-", 1),
    ("sk_live_", 1),
    ("sk_test_", 1),
    ("rk_live_", 1),
    ("rk_test_", 1),
    ("whsec_", 1),
    ("dckr_pat_", 1),
    ("dop_v1_", 1),
    ("shpat_", 1),
    ("lin_api_", 1),
    ("sk-", 16),
    ("npm_", 16),
    ("hf_", 16),
    ("pypi-", 16),
    ("aiza", 16),
    ("ya29.", 10),
    ("eyj", 10),
];

/// What a setting with a secret is called. The end of its name is enough.
const SETTINGS: [&str; 20] = [
    "password",
    "passwd",
    "passphrase",
    "pwd",
    "secret",
    "secrets",
    "token",
    "tokens",
    "apikey",
    "api_key",
    "api-key",
    "accesskey",
    "access_key",
    "access-key",
    "accountkey",
    "private_key",
    "private-key",
    "credential",
    "credentials",
    "authorization",
];

fn has_known_shape(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("-----begin")
        || PREFIXES
            .iter()
            .any(|(prefix, least)| has_prefixed_token(&lower, prefix, *least))
        || has_key_id(text)
        || has_login_in_address(text)
        || SETTINGS.iter().any(|name| is_set(&lower, name))
        || has_login_header(text, &lower)
        || has_bot_token(text)
}

/// Where the text goes on behind each `part`, and what is in front of it.
fn around<'a>(text: &'a str, part: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    text.match_indices(part)
        .map(move |(i, _)| (&text[..i], &text[i + part.len()..]))
}

fn count_leading(text: &str, holds: impl Fn(u8) -> bool) -> usize {
    text.bytes().take_while(|b| holds(*b)).count()
}

fn ends_a_word(text: &str) -> bool {
    !text.ends_with(|c: char| c.is_ascii_alphanumeric())
}

/// Within a word, as in `highs_and_lows`, only a long one counts.
fn has_prefixed_token(lower: &str, prefix: &str, least: usize) -> bool {
    around(lower, prefix).any(|(before, after)| {
        let length = count_leading(after, |b| b.is_ascii_alphanumeric());
        length >= if ends_a_word(before) { least } else { 16 }
    })
}

/// `AKIA` and the like with 16 capitals and digits.
fn has_key_id(text: &str) -> bool {
    ["AKIA", "ASIA", "ABIA", "ACCA"].iter().any(|prefix| {
        around(text, prefix).any(|(before, after)| {
            let is_letter = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit();
            ends_a_word(before) && count_leading(after, is_letter) >= 16
        })
    })
}

/// `https://name:password@host`
fn has_login_in_address(text: &str) -> bool {
    around(text, "://").any(|(_, after)| {
        let host = after.split(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#'));
        host.take(1).any(|host| host.contains('@'))
    })
}

/// `password=x`, `"token": "x"`
fn is_set(lower: &str, name: &str) -> bool {
    let is_quote = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | '`');
    around(lower, name).any(|(_, after)| {
        let value = after.trim_start_matches(is_quote).strip_prefix(['=', ':']);
        value.is_some_and(|v| v.contains(|c: char| c.is_alphanumeric()))
    })
}

/// `Bearer x`, and `Basic x` when it holds a login.
fn has_login_header(text: &str, lower: &str) -> bool {
    let header = |scheme: &'static str| {
        around(lower, scheme).filter_map(move |(before, after)| {
            let value = after.trim_start();
            (ends_a_word(before) && value.len() < after.len()).then_some(value.len())
        })
    };
    let is_token = |b: u8| b.is_ascii_graphic();
    header("bearer").any(|left| count_leading(&text[text.len() - left..], is_token) >= 8)
        || header("basic").any(|left| from_base64(&text[text.len() - left..], 0).contains(':'))
}

/// `123456789:` with 35 letters
fn has_bot_token(text: &str) -> bool {
    around(text, ":").any(|(before, after)| {
        let digits = before.bytes().rev().take_while(u8::is_ascii_digit).count();
        let is_letter = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
        digits >= 8 && count_leading(after, is_letter) >= 30
    })
}

/// Long text without a word in it: letters and digits that change all the time, or hex
/// digits where no hash belongs.
fn has_random_run(text: &str, holds_hash: bool) -> bool {
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/');
    let kind = |b: u8| match b {
        b'a'..=b'z' => 0,
        b'A'..=b'Z' => 1,
        b'0'..=b'9' => 2,
        _ => 3,
    };
    let is_mixed = |run: &str| {
        let kinds: Vec<_> = run.bytes().map(kind).collect();
        // A `/` only ends a short name, as in `tasks/M02/s1`.
        let changes = kinds
            .windows(2)
            .filter(|w| w[0] != w[1] && !w.contains(&3))
            .count();
        run.len() >= 24 && (0..3).all(|k| kinds.contains(&k)) && changes * 5 >= run.len() * 2
    };
    let is_hex = |run: &str| run.len() >= 32 && run.bytes().all(|b| b.is_ascii_hexdigit());
    text.split(|c: char| !is_part(c)).any(is_mixed)
        || (!holds_hash && text.split(|c: char| !c.is_ascii_alphanumeric()).any(is_hex))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::contracts::{
        Action, CertificationStatus, Grant, IdentityStatus, PlatformStatus, PolicyStatus,
    };

    #[derive(Default)]
    struct Recording(Vec<AuditEvent>);

    impl AuditStorePort for Recording {
        fn next_decision_id(&mut self) -> Result<String, PortError> {
            Ok("decision-1".to_owned())
        }
        fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
            self.0.push(event.clone());
            Ok(())
        }
    }

    /// `append_audit` may use the audit port only.
    struct Untouched;

    impl RegistryPort for Untouched {
        fn grant(&self, _: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
            unreachable!()
        }
        fn register_verified(&mut self, _: Grant) -> Result<(), PortError> {
            unreachable!()
        }
        fn revoke(&mut self, _: &str) -> Result<(), PortError> {
            unreachable!()
        }
    }
    impl IdentityPort for Untouched {
        fn verify(&self, _: &Grant) -> Result<IdentityStatus, PortError> {
            unreachable!()
        }
    }
    impl CertificationPort for Untouched {
        fn certification(&self, _: &Grant) -> Result<CertificationStatus, PortError> {
            unreachable!()
        }
    }
    impl ClockPort for Untouched {
        fn now_utc(&self) -> Result<String, PortError> {
            unreachable!()
        }
    }
    impl PolicyPort for Untouched {
        fn policy(&self, _: &AuthorityRequest) -> Result<PolicyStatus, PortError> {
            unreachable!()
        }
    }
    impl PlatformStatusPort for Untouched {
        fn status(&self, _: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
            unreachable!()
        }
    }

    fn snapshot(readable: bool) -> RequestSnapshot {
        RequestSnapshot {
            request: AuthorityRequest {
                subject: "agent-x".to_owned(),
                action: Action::PrMerge,
                resource: "example/repo".to_owned(),
                target: "develop".to_owned(),
                pr_number: Some(7),
                head_sha: Some("1".repeat(40)),
                asset: None,
            },
            now: readable.then(|| "2026-12-15T00:00:00Z".to_owned()),
            grant: None,
            identity: None,
            certification: None,
            policy: readable.then(|| PolicyStatus {
                dispatch_enabled: true,
                budget_available: true,
                policy_digest: "a".repeat(64),
                loop_fingerprint: "b".repeat(64),
                protected_paths: Vec::new(),
            }),
            platform: None,
        }
    }

    fn append(
        snapshot: &RequestSnapshot,
        decision: &Decision,
        external_operation_id: Option<&str>,
    ) -> (Result<String, PortError>, Vec<AuditEvent>) {
        let mut audit = Recording::default();
        let mut ports = EvaluatePorts {
            registry: &Untouched,
            identity: &Untouched,
            certification: &Untouched,
            clock: &Untouched,
            policy: &Untouched,
            platform: &Untouched,
            audit: &mut audit,
        };
        let result = append_audit(&mut ports, snapshot, decision, external_operation_id);
        (result, audit.0)
    }

    fn rationale() -> Rationale {
        Rationale {
            reason: "sample".to_owned(),
            evidence_refs: vec!["missing:clock".to_owned()],
        }
    }

    #[test]
    fn s_da_04_6_append_audit_records_what_it_is_given() {
        let decision = Decision::Reconcile(rationale());
        let (result, events) = append(&snapshot(true), &decision, Some("fake-merge-1"));
        assert_eq!(result, Ok("decision-1".to_owned()));
        assert_eq!(events[0].decision_id, "decision-1");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].decision, decision);
        assert_eq!(
            events[0].external_operation_id.as_deref(),
            Some("fake-merge-1")
        );
        assert_eq!(events[0].time, "2026-12-15T00:00:00Z");
    }

    #[test]
    fn s_da_06_7_placeholder_events_are_blocked_or_denied() {
        let listed = Rationale {
            evidence_refs: vec!["missing:clock".to_owned(), "missing:policy".to_owned()],
            ..rationale()
        };
        for (decision, recorded) in [
            (
                Decision::Denied(rationale()),
                Decision::Denied(listed.clone()),
            ),
            (
                Decision::Blocked(rationale()),
                Decision::Blocked(listed.clone()),
            ),
            (
                Decision::Wait(rationale()),
                Decision::Blocked(listed.clone()),
            ),
            (Decision::Reconcile(rationale()), Decision::Blocked(listed)),
        ] {
            let (result, events) = append(&snapshot(false), &decision, None);
            assert!(result.is_ok());
            assert_eq!(events[0].decision, recorded);
            assert_eq!(events[0].time, AUDIT_TIME_PLACEHOLDER);
            assert_eq!(events[0].policy_digest, AUDIT_DIGEST_PLACEHOLDER);
        }
    }

    /// Checked here, not left to the store: this is what stands before an execution.
    #[test]
    fn s_da_04_6_allowed_is_never_recorded_with_missing_evidence() {
        let clean = Rationale {
            evidence_refs: vec!["grant".to_owned()],
            ..rationale()
        };
        for (readable, rationale) in [(true, rationale()), (false, clean.clone())] {
            let decision = Decision::Allowed(rationale);
            let (result, events) = append(&snapshot(readable), &decision, None);
            assert!(matches!(result, Err(PortError::Rejected(_))));
            assert_eq!(events, []);
        }
        let (result, events) = append(&snapshot(true), &Decision::Allowed(clean), None);
        assert_eq!((result.is_ok(), events.len()), (true, 1));
    }
}
