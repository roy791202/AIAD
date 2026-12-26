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
    let (snapshot, suspicious) = collect(ports, request);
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
    collect(ports, request).0
}

/// The snapshot, and the fields that look like a credential.
fn collect(
    ports: &EvaluatePorts<'_>,
    request: &AuthorityRequest,
) -> (RequestSnapshot, Vec<&'static str>) {
    let suspicious = credential_like_fields(request);
    if !suspicious.is_empty() {
        let request = without_text(request);
        let snapshot = RequestSnapshot {
            now: ports.clock.now_utc().ok(),
            policy: ports.policy.policy(&request).ok(),
            request,
            grant: None,
            identity: None,
            certification: None,
            platform: None,
        };
        return (snapshot, suspicious);
    }
    let policy = ports.policy.policy(request).ok();
    let platform = ports.platform.status(request).ok();
    let grant = ports.registry.grant(request).ok().flatten();
    let identity = grant.as_ref().map(|g| ports.identity.verify(g));
    let certification = grant.as_ref().map(|g| ports.certification.certification(g));
    let snapshot = RequestSnapshot {
        request: request.clone(),
        // Last, so that a grant that expires while the rest is read has expired.
        now: ports.clock.now_utc().ok(),
        grant,
        identity: identity.and_then(Result::ok),
        certification: certification.and_then(Result::ok),
        policy,
        platform,
    };
    (snapshot, suspicious)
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
// cannot find
// - a password that stands alone, or a token with a prefix that is not on the list below;
// - every AWS secret key that stands alone: it has no prefix, so it is found only by how
//   often its letters change, and a few do not change often enough. The same goes for any
//   other random text without a prefix;
// - a key of only hex digits in `head_sha`, the version or the digest: a hash belongs there
//   and looks the same;
// - a token that needs some length, such as `sk-` or `hf_`, with only letters behind it that
//   is cut into two fields: `sk-app` and `develop` look the same;
// - some values with a plain blank within them, behind `Bearer`, as the login in an address
//   or as an AWS key ID: a blank ends a word, or whole sentences would look like one token;
// - text that was encrypted or taken apart in an unusual way.
//
// So it is no promise that the audit holds no secret: whoever makes a request still must not
// put one into it. When in doubt it says yes: that costs a merge by hand, the other mistake
// a leak.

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
    let looks_like_one = |text: &str, holds_hash, is_row| {
        let looks = |r: &Reading| {
            let mended = Mended::new(&r.text);
            has_known_shape(&mended, r.is_run_together, is_row)
                || has_random_run(&r.text, holds_hash)
                || (!mended.breaks.is_empty() && has_random_run(&mended.text, holds_hash))
        };
        // Most of them show at once, without any other way to read the text.
        looks(&Reading::of(text)) || readings(text).iter().skip(1).any(looks)
    };
    let mut found: Vec<_> = filled()
        .filter(|(_, text, holds_hash)| {
            text.len() > LONGEST_TEXT || looks_like_one(text, *holds_hash, false)
        })
        .map(|(name, ..)| name)
        .collect();
    if found.is_empty() {
        // Each on a line of its own, which reads like one text that is broken there. A hash
        // is left out: it would make a long token out of any short name before it.
        let row: String = filled()
            .map(
                |(_, text, holds_hash)| match holds_hash && is_hex_only(text) {
                    true => "|".to_owned(),
                    false => format!("{text}\n"),
                },
            )
            .collect();
        if looks_like_one(&row, asset.is_some(), true) {
            found.push("combined");
        }
    }
    found
}

fn is_hex_only(text: &str) -> bool {
    let digits = text.strip_prefix("sha256:").unwrap_or(text);
    digits.len() >= 7 && digits.bytes().all(|b| b.is_ascii_hexdigit())
}

/// One way to read a text.
#[derive(PartialEq)]
struct Reading {
    text: String,
    /// Blanks were taken out, so nothing tells any more where a word starts or ends.
    is_run_together: bool,
}

impl Reading {
    fn of(text: &str) -> Reading {
        Reading {
            text: text.to_owned(),
            is_run_together: false,
        }
    }
}

/// The text, and what it says once blanks, escapes and encodings are taken away, up to
/// three of them on top of each other.
fn readings(text: &str) -> Vec<Reading> {
    let mut found = vec![Reading::of(text)];
    let mut start = 0;
    for _ in 0..3 {
        let end = found.len();
        for i in start..end {
            let (text, together) = (found[i].text.clone(), found[i].is_run_together);
            let encoded = (0..4).map(|skip| (legible(&from_base64(&text, skip)), false));
            let hex = (0..2).map(|skip| (legible(&from_hex(&text, skip)), false));
            let plain = [(without_gaps(&text), true), (unescaped(&text), together)];
            for (text, is_run_together) in plain.into_iter().chain(encoded).chain(hex) {
                if !text.is_empty() && !found.iter().any(|r| r.text == text) {
                    found.push(Reading {
                        text,
                        is_run_together,
                    });
                }
            }
        }
        start = end;
    }
    found
}

/// The parts of a decoded text that can be read. Of a plain name hardly any are left, which
/// saves looking through the rest.
fn legible(decoded: &str) -> String {
    let parts = decoded.split(char::REPLACEMENT_CHARACTER);
    let parts: Vec<_> = parts.filter(|part| part.trim().len() >= 4).collect();
    parts.join(" ")
}

/// Quotes, line ends, unusual blanks and what cannot be seen: all that can stand within a
/// word without ending it. A normal blank does end it.
fn is_break(c: char) -> bool {
    matches!(c, '\'' | '"' | '`')
        || !(c == ' ' || c.is_ascii_graphic() || is_clear_text(&c.to_string()))
}

/// Without blanks either.
fn without_gaps(text: &str) -> String {
    text.chars()
        .filter(|c| *c != ' ' && !is_break(*c))
        .collect()
}

/// A text without its breaks, but with where they were.
struct Mended {
    text: String,
    lower: String,
    breaks: Vec<usize>,
}

impl Mended {
    fn new(broken: &str) -> Mended {
        let (mut text, mut breaks) = (String::new(), Vec::new());
        let mut rest = broken;
        while !rest.is_empty() {
            let word = rest.find(|c| c == ' ' || is_break(c)).unwrap_or(rest.len());
            if word > 0 {
                text.push_str(&rest[..word]);
                rest = &rest[word..];
                continue;
            }
            let end = rest.find(|c| c != ' ' && !is_break(c));
            let (gap, after) = rest.split_at(end.unwrap_or(rest.len()));
            // Blanks beside a line end are how the next line is set in.
            let ends_line = gap.contains(|c: char| c != ' ' && c.is_whitespace());
            if gap.contains(' ') && !ends_line {
                text.push(' ');
            }
            breaks.extend(gap.contains(is_break).then_some(text.len()));
            rest = after;
        }
        Mended {
            lower: text.to_ascii_lowercase(),
            text,
            breaks,
        }
    }

    fn has_break_within(&self, from: usize, to: usize) -> bool {
        self.breaks.iter().any(|at| from < *at && *at < to)
    }

    fn starts_word(&self, at: usize) -> bool {
        !self.text[..at].ends_with(|c: char| c.is_ascii_alphanumeric()) || self.breaks.contains(&at)
    }
}

/// `%5F`, `\x5f`, `\u005f`, `&#95;` and `&#x5f;` as the letter they stand for, wide letters
/// as normal ones, and no other backslash.
fn unescaped(text: &str) -> String {
    let mut read = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        // These two stand for a byte, and a character may take several of them.
        let byte = match c {
            '%' => number(after, 2, 16),
            '\\' if after.starts_with('x') => number(&after[1..], 2, 16),
            _ => None,
        };
        let letter = match c {
            '\\' if after.starts_with('u') => number(&after[1..], 4, 16),
            '&' if after.starts_with("#x") || after.starts_with("#X") => entity(&after[2..], 16),
            '&' if after.starts_with('#') => entity(&after[1..], 10),
            '\\' => Some((None, after)),
            '\u{ff01}'..='\u{ff5e}' => Some((char::from_u32(u32::from(c) - 0xfee0), after)),
            _ => Some((Some(c), after)),
        };
        if let Some((byte, after)) = byte {
            read.extend(byte.and_then(|b| u8::try_from(u32::from(b)).ok()));
            rest = after;
            continue;
        }
        // An escape that is none is left as it is.
        let (letter, after) = letter.unwrap_or(((c != '\\').then_some(c), after));
        read.extend(letter.map(String::from).unwrap_or_default().into_bytes());
        rest = after;
    }
    String::from_utf8_lossy(&read).into_owned()
}

/// The character with the number in the first `digits` letters, and the text behind them.
fn number(text: &str, digits: usize, radix: u32) -> Option<(Option<char>, &str)> {
    let digits = text.get(..digits)?;
    let is_number = digits.chars().all(|c| c.is_digit(radix));
    let code = u32::from_str_radix(digits, radix)
        .ok()
        .filter(|_| is_number)?;
    Some((Some(char::from_u32(code)?), &text[digits.len()..]))
}

/// As [`number`], up to the `;` that ends it.
fn entity(text: &str, radix: u32) -> Option<(Option<char>, &str)> {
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

/// Runs of at least eight letters that each stand for `bits` bits, as text. What is no
/// text becomes a character that matches nothing.
fn decoded(text: &str, skip: usize, bits: u32, value: impl Fn(u8) -> Option<u8>) -> String {
    let mut read = Vec::new();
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
                read.push((held >> count & 0xff) as u8);
            }
        }
        read.push(b' ');
    }
    String::from_utf8_lossy(&read).into_owned()
}

/// Prefixes of tokens, each with the letters that may follow besides `A-Z a-z 0-9`, and how
/// many have to follow. This is as the issuers write them, not one rule for all: a rule that
/// stops at `-` misses some, and one that goes on at `-` takes `sk-learn-for-beginners` for
/// a token. The ones with 1 are distinct enough to be found when the rest was cut off.
///
/// The last value says whether a long one counts within a word too; it does not where words
/// end like that, as in `task-`, `laughs_` or `kotlin_api_`. A prefix with capitals has to
/// be written like that; the others are found in capitals as well.
const PREFIXES: [(&str, &str, usize, bool); 67] = [
    ("github_pat_", "-_", 1, true),
    ("ghp_", "", 1, true),
    ("gho_", "", 1, true),
    ("ghu_", "", 1, true),
    ("ghs_", "", 1, false),
    ("ghr_", "", 1, true),
    ("glpat-", "-_", 1, true),
    ("glptt-", "", 1, true),
    ("gldt-", "-_", 1, true),
    ("xoxa-", "", 1, true),
    ("xoxb-", "", 1, true),
    ("xoxc-", "", 1, true),
    ("xoxd-", "-_%+/", 1, true),
    ("xoxe-", "", 1, true),
    ("xoxp-", "", 1, true),
    ("xoxr-", "", 1, true),
    ("xoxs-", "", 1, true),
    ("xapp-1-", "", 1, false),
    ("xapp-", "", 16, false),
    ("sk-ant-", "-_", 1, false),
    ("sk-proj-", "-_", 1, false),
    ("sk-svcacct-", "-_", 1, false),
    ("sk-admin-", "-_", 40, false),
    ("sk-or-v1-", "", 1, false),
    ("sk-", "", 16, false),
    ("sk_live_", "", 1, false),
    ("rk_live_", "", 1, false),
    ("sk_test_", "", 8, false),
    ("rk_test_", "", 8, false),
    ("whsec_", "+/", 1, true),
    ("dckr_pat_", "-_", 1, true),
    ("dop_v1_", "", 1, false),
    ("doo_v1_", "", 1, false),
    ("dor_v1_", "", 1, false),
    ("shpat_", "", 1, true),
    ("shpss_", "", 1, true),
    ("shpca_", "", 1, true),
    ("shppa_", "", 1, true),
    ("lin_api_", "", 16, false),
    ("npm_", "", 16, false),
    ("hf_", "", 16, false),
    ("pypi-ageichlwas5vcmc", "-_", 1, false),
    ("pypi-", "", 16, false),
    ("AIza", "-_", 16, false),
    ("ya29.", "-_", 10, false),
    ("eyJ", "-_", 10, false),
    ("glrt-", "-_", 1, false),
    ("glrtr-", "-_", 1, false),
    ("glcbt-", "-_", 1, false),
    ("glft-", "-_", 1, false),
    ("glimt-", "-_", 1, false),
    ("glsoat-", "-_", 1, false),
    ("glffct-", "-_", 1, false),
    ("glwt-", "-_", 1, false),
    ("gljsrt-", "-_", 1, false),
    ("glagent-", "-_", 1, false),
    ("gloas-", "-_", 1, false),
    ("GR1348941", "-_", 1, false),
    ("GOCSPX-", "-_", 1, false),
    ("xwfp-", "", 1, false),
    ("xoxo-", "", 1, false),
    ("sk_org_live_", "", 1, false),
    ("sk_org_test_", "", 8, false),
    ("AQ.Ab", "-_", 10, false),
    ("1//0", "-_", 16, false),
    ("ABSK", "+/", 40, false),
    ("pypi-", "-_", 85, false),
];

/// Whoever knows such an address can post to it.
const WEBHOOKS: [&str; 3] = [
    "hooks.slack.com/services/",
    "hooks.slack.com/workflows/",
    "hooks.slack.com/t",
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

/// A row is all the fields together. What only its length speaks for has to look like a token
/// in other ways there, because a name goes on in the next field.
fn has_known_shape(mended: &Mended, together: bool, is_row: bool) -> bool {
    mended.lower.contains("-----begin")
        || WEBHOOKS
            .iter()
            .any(|address| mended.lower.contains(address))
        || has_prefixed_token(mended, together, is_row)
        || SETTINGS.iter().any(|name| is_set(&mended.lower, name))
        || has_bot_token(&mended.text)
        || (!together
            && (has_key_id(mended)
                || has_login_in_address(&mended.text)
                || has_login_header(mended, is_row)))
}

/// Where the text goes on behind each `part`, and what is in front of it.
fn around<'a>(text: &'a str, part: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    text.match_indices(part)
        .map(move |(i, _)| (&text[..i], &text[i + part.len()..]))
}

fn count_leading(text: &str, holds: impl Fn(u8) -> bool) -> usize {
    text.bytes().take_while(|b| holds(*b)).count()
}

fn has_prefixed_token(mended: &Mended, together: bool, is_row: bool) -> bool {
    PREFIXES.iter().any(|(prefix, others, least, within_word)| {
        let is_exact = prefix.contains(|c: char| c.is_ascii_uppercase());
        let text = if is_exact {
            &mended.text
        } else {
            &mended.lower
        };
        around(text, prefix).any(|(before, after)| {
            let (start, end) = (before.len(), before.len() + prefix.len());
            let is_letter = |b: u8| b.is_ascii_alphanumeric() || others.as_bytes().contains(&b);
            let body = &after[..count_leading(after, is_letter)];
            let could_be_words = !body.contains(|c: char| c.is_ascii_digit())
                && !mended.has_break_within(start, end);
            if *least > 1 && (together || (is_row && could_be_words)) {
                return false;
            }
            (mended.starts_word(start) && body.len() >= *least)
                || (*within_word && body.len() >= 16)
        })
    })
}

/// `AKIA` and the like with 16 capitals and digits.
fn has_key_id(mended: &Mended) -> bool {
    ["AKIA", "ASIA", "ABIA", "ACCA"].iter().any(|prefix| {
        around(&mended.text, prefix).any(|(before, after)| {
            let is_letter = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit();
            mended.starts_word(before.len()) && count_leading(after, is_letter) >= 16
        })
    })
}

/// `https://name:password@host`
fn has_login_in_address(text: &str) -> bool {
    around(text, "://").any(|(_, after)| {
        let host = after.split([' ', '/', '?', '#']);
        host.take(1).any(|host| host.contains('@'))
    })
}

/// `password=x`, `"token": "x"`
fn is_set(lower: &str, name: &str) -> bool {
    around(lower, name).any(|(_, after)| {
        let value = after
            .trim_start_matches([' ', '\\'])
            .strip_prefix(['=', ':']);
        value.is_some_and(|v| v.contains(|c: char| c.is_alphanumeric()))
    })
}

/// `Bearer x` when `x` does not look like a word, and `Basic x` when it holds a login.
fn has_login_header(mended: &Mended, is_row: bool) -> bool {
    let values = |scheme: &'static str| {
        around(&mended.lower, scheme).filter_map(move |(before, _)| {
            let end = before.len() + scheme.len();
            let after = &mended.text[end..];
            // In a row, `agent-bearer` is a name that the next field follows.
            let start = before.len();
            let is_scheme = mended.starts_word(start)
                && (!is_row
                    || mended.breaks.contains(&start)
                    || before.is_empty()
                    || before.ends_with([' ', ':']));
            let is_apart = after.starts_with(' ') || mended.breaks.contains(&end);
            let value = after.trim_start().split(' ').next()?;
            (is_scheme && is_apart).then_some(value)
        })
    };
    let is_token = |value: &str| {
        let is_other_case = |w: &[u8]| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase();
        let changes = value.as_bytes().windows(2).filter(|w| is_other_case(w));
        let mut parts = value.split(|c: char| !c.is_ascii_alphanumeric());
        (value.len() >= 8 && value.contains(|c: char| c.is_ascii_digit()))
            || parts.any(|part| part.len() > 16)
            || (value.len() >= 20 && changes.count() >= 4)
    };
    let is_login = |value: &str| {
        let login = from_base64(value, 0);
        login.contains(':') && login.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
    };
    values("bearer").any(is_token) || values("basic").any(is_login)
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
    let is_hex = |run: &str| run.len() >= 32;
    text.split(|c: char| !is_part(c)).any(is_mixed)
        || (!holds_hash && text.split(|c: char| !c.is_ascii_hexdigit()).any(is_hex))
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
