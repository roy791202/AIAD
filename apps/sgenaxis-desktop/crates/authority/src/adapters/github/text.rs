//! What may go into a command, and what a printed answer says. No access to anything.
use serde_json::Value;

/// `owner/name`, each of them plain.
pub(super) fn is_repository(text: &str) -> bool {
    text.split_once('/').is_some_and(|(owner, name)| {
        !name.contains('/') && is_plain_path(owner) && is_plain_path(name)
    })
}

/// Letters, digits, `.`, `_`, `-` and single `/` in between, and no part that is only dots:
/// nothing that means anything else in an address or an argument.
pub(super) fn is_plain_path(text: &str) -> bool {
    !text.starts_with('-')
        && text.split('/').all(|part| {
            part.contains(|c: char| c != '.')
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
}

pub(super) fn is_commit(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A printed answer. `None` unless it is one JSON value in which no key is repeated.
pub(super) fn parsed(json: &str) -> Option<Value> {
    let answer = serde_json::from_str(json).ok()?;
    (count_colons(json) == count_keys(&answer)).then_some(answer)
}

/// Keys of all objects, at every depth.
fn count_keys(value: &Value) -> usize {
    match value {
        Value::Object(fields) => fields.values().map(|v| 1 + count_keys(v)).sum(),
        Value::Array(items) => items.iter().map(count_keys).sum(),
        _ => 0,
    }
}

/// Colons outside of texts, for valid JSON: one for each key that was written. A repeated
/// key is written twice and kept once, so then there are more of them than keys.
fn count_colons(json: &str) -> usize {
    let (mut colons, mut in_text, mut is_escaped) = (0, false, false);
    for byte in json.bytes() {
        match byte {
            _ if is_escaped => is_escaped = false,
            b'\\' => is_escaped = true,
            b'"' => in_text = !in_text,
            b':' if !in_text => colons += 1,
            _ => {}
        }
    }
    colons
}
