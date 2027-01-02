//! What may go into a command, and what a printed answer says. No access to anything.
//! The engine has the same checks, but does not give them out.
use serde_json::Value;

/// `owner/name`, each of them plain.
pub(crate) fn is_repository(text: &str) -> bool {
    text.split_once('/').is_some_and(|(owner, name)| {
        !name.contains('/') && is_plain_path(owner) && is_plain_path(name)
    })
}

/// Letters, digits, `.`, `_`, `-` and single `/` in between, and no part that is only dots:
/// nothing that means anything else in an address or an argument.
pub(crate) fn is_plain_path(text: &str) -> bool {
    !text.starts_with('-')
        && text.split('/').all(|part| {
            part.contains(|c: char| c != '.')
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
}

pub(crate) const WORKFLOWS: &str = ".github/workflows";

/// A plain file right in the folder of the workflows.
pub(crate) fn is_workflow(path: &str) -> bool {
    let name = path
        .strip_prefix(WORKFLOWS)
        .and_then(|rest| rest.strip_prefix('/'));
    name.is_some_and(|name| {
        let is_yaml = name.ends_with(".yml") || name.ends_with(".yaml");
        is_yaml && !name.contains('/') && is_plain_path(name)
    })
}

pub(crate) fn is_commit(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Written the way a number is printed, and not zero.
pub(crate) fn is_number(text: &str) -> bool {
    text.parse::<u64>()
        .is_ok_and(|number| number > 0 && number.to_string() == text)
}

/// A time in the one form in which times can be compared: `2026-12-15T00:00:00Z`.
pub(crate) fn time_of(value: &Value) -> Option<&str> {
    let form = b"0000-00-00T00:00:00Z";
    value.as_str().filter(|text| {
        text.len() == form.len()
            && text.bytes().zip(form).all(|(byte, form)| match form {
                b'0' => byte.is_ascii_digit(),
                _ => byte == *form,
            })
    })
}

/// The same for every way to write a name that a system which ignores the case takes for it.
pub(crate) fn folded(path: &str) -> String {
    path.to_uppercase().to_lowercase()
}

/// A printed answer. `None` unless it is one JSON value in which no key is repeated.
pub(crate) fn parsed(json: &str) -> Option<Value> {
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
