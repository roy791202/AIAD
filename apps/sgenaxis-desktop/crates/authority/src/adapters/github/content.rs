//! A file of the repository, as the platform sends it. No access to anything.
use super::text::address_part;
use serde_json::Value;

/// The bytes. `None` unless the answer is this file, of this commit, and all of it.
pub fn content_of(
    answer: &Value,
    repository: &str,
    file: &str,
    commit: &str,
    most: usize,
) -> Option<Vec<u8>> {
    let address = address_part(answer["url"].as_str()?, repository, "contents")?;
    let is_asked = answer["type"] == "file"
        && answer["path"] == file
        && address == format!("{file}?ref={commit}")
        && answer["encoding"] == "base64";
    let size = usize::try_from(answer["size"].as_u64()?).ok()?;
    if !is_asked || size > most {
        return None;
    }
    decoded(answer["content"].as_str()?).filter(|bytes| bytes.len() == size)
}

/// Base64 in lines, as the platform sends it. `None` if a letter does not belong there.
fn decoded(text: &str) -> Option<Vec<u8>> {
    let letters: Vec<u8> = text.bytes().filter(|b| *b != b'\n').collect();
    let mut bytes = Vec::new();
    let mut groups = letters.chunks(4).peekable();
    while let Some(group) = groups.next() {
        // Only the last group may be filled up, with one or two signs.
        let filling = group.iter().rev().take_while(|b| **b == b'=').count();
        if group.len() != 4 || filling > 2 || (filling > 0 && groups.peek().is_some()) {
            return None;
        }
        let mut bits = 0;
        for letter in &group[..4 - filling] {
            bits = bits << 6 | value_of(*letter)?;
        }
        bits <<= 6 * filling;
        bytes.extend_from_slice(&bits.to_be_bytes()[1..4 - filling]);
    }
    Some(bytes)
}

fn value_of(letter: u8) -> Option<u32> {
    let value = match letter {
        b'A'..=b'Z' => letter - b'A',
        b'a'..=b'z' => letter - b'a' + 26,
        b'0'..=b'9' => letter - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    };
    Some(value.into())
}
