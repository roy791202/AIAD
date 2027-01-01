//! What may go into a command, and what a printed answer says. No access to anything.
use serde_json::Value;
use std::collections::BTreeSet;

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

/// What comes after the kind, in an address of that kind in the repository.
pub(super) fn address_part<'a>(address: &'a str, repository: &str, kind: &str) -> Option<&'a str> {
    let (owner, name) = repository.split_once('/')?;
    let parts: Vec<&str> = address.splitn(8, '/').collect();
    let (rest, start) = parts.split_last()?;
    let expected = ["https:", "", "api.github.com", "repos", owner, name, kind];
    (start == expected).then_some(rest)
}

/// A time in the one form in which times can be compared.
pub(super) fn time_of(value: &Value) -> Option<&str> {
    value.as_str().filter(|time| is_utc_second(time))
}

/// `2026-12-15T00:00:00Z`, the one way in which GitHub writes a time. Only texts of one
/// form can be compared, and only a time that exists is one.
fn is_utc_second(text: &str) -> bool {
    let form = b"0000-00-00T00:00:00Z";
    let has_form = text.len() == form.len()
        && text.bytes().zip(form).all(|(byte, form)| match form {
            b'0' => byte.is_ascii_digit(),
            _ => byte == *form,
        });
    // Two digits at a time; the form is checked first, so that they are there.
    let number = |at: usize| text[at..at + 2].parse::<u32>().unwrap_or(u32::MAX);
    has_form && {
        let days = match number(5) {
            // That a year has no 29th does not matter for the order.
            2 => 29,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => 0,
        };
        (1..=days).contains(&number(8)) && number(11) < 24 && number(14) < 60 && number(17) < 60
    }
}

/// Whether each entry has a number, and no two of them the same.
pub(super) fn is_each_once(entries: &[Value]) -> bool {
    let ids: Option<BTreeSet<u64>> = entries.iter().map(|entry| entry["id"].as_u64()).collect();
    ids.is_some_and(|ids| ids.len() == entries.len())
}
