//! What the Owner settled by hand: one line for an operation that the program will not go on
//! with by itself. Here is only how such a line looks and when it is valid; nothing here
//! writes one, and what it has to agree with is checked in `comparison`.
//!
//! An operation has one settlement at most, and it is final.
use crate::clock::utc_day;
use eluslot_authority::core::contracts::is_clear_text;
use serde_json::Value;

/// The first line. Without it the file was not made for this, or lost its content.
pub const HEADER: &str = "{\"settlements\":1}\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettlementKind {
    /// It was let through, and the engine did not send it.
    NotSent,
    /// It was sent, and the Owner confirmed that it is not merged.
    NotMerged,
    /// It is merged, and the Owner confirmed what came of the check; the conclusion says it.
    Merged,
    /// The engine recorded that the check after the merge failed, and the Owner dealt with it.
    FailedCheck,
}

const KINDS: [(SettlementKind, &str); 4] = [
    (SettlementKind::NotSent, "not_sent"),
    (SettlementKind::NotMerged, "not_merged"),
    (SettlementKind::Merged, "merged"),
    (SettlementKind::FailedCheck, "failed_check"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settlement {
    pub operation_key: String,
    pub grant_id: String,
    pub version: u64,
    pub kind: SettlementKind,
    pub conclusion: String,
    /// `YYYY-MM-DDTHH:MM:SSZ`.
    pub settled_at: String,
    /// Where the Owner proved it, as for a revocation: `pull/7/review/12/commit/<commit>`.
    pub approval_ref: String,
}

impl Settlement {
    /// Whether each field is in its form. Whether the Owner really approved it is asked by
    /// whoever writes it.
    pub fn is_valid(&self) -> bool {
        let texts = [
            &self.operation_key,
            &self.grant_id,
            &self.conclusion,
            &self.approval_ref,
        ];
        let is_clear = |text: &&String| is_clear_text(text) && text.trim() == text.as_str();
        texts.iter().all(is_clear)
            && (1..=i64::MAX as u64).contains(&self.version)
            && is_time(&self.settled_at)
            && is_reference(&self.approval_ref)
    }

    /// The line for a file that is `after` bytes long so far. `None` if it is not valid.
    pub fn to_line(&self, after: usize) -> Option<String> {
        let (_, kind) = KINDS.iter().find(|(kind, _)| *kind == self.kind)?;
        let fields = [
            ("operation_key", Value::from(self.operation_key.as_str())),
            ("grant_id", self.grant_id.as_str().into()),
            ("version", self.version.into()),
            ("kind", (*kind).into()),
            ("conclusion", self.conclusion.as_str().into()),
            ("settled_at", self.settled_at.as_str().into()),
            ("approval_ref", self.approval_ref.as_str().into()),
        ];
        // In a fixed order: that of a `serde_json` object depends on how the library was built.
        let fields = fields.map(|(name, value)| format!("\"{name}\":{value}"));
        let fields = fields.join(",");
        let line = format!("{{\"after\":{after},\"settled\":{{{fields}}}}}\n");
        self.is_valid().then_some(line)
    }

    /// Only a line exactly as [`Settlement::to_line`] writes it, its end included; so no field
    /// can be missing, twice or too much. With it, how long the file was for its writer.
    fn from_line(line: &str) -> Option<(usize, Self)> {
        let value: Value = serde_json::from_str(line).ok()?;
        let fields = value.get("settled")?;
        let text = |name: &str| fields.get(name)?.as_str().map(str::to_owned);
        let name = text("kind")?;
        let settlement = Self {
            operation_key: text("operation_key")?,
            grant_id: text("grant_id")?,
            version: fields.get("version")?.as_u64()?,
            kind: KINDS.iter().find(|(_, known)| *known == name)?.0,
            conclusion: text("conclusion")?,
            settled_at: text("settled_at")?,
            approval_ref: text("approval_ref")?,
        };
        let after = usize::try_from(value.get("after")?.as_u64()?).ok()?;
        let is_same = settlement.to_line(after).as_deref() == Some(line);
        is_same.then_some((after, settlement))
    }

    /// All that a file holds, in order. `None` if any of it is not as it was written.
    pub fn all(text: &str) -> Option<Vec<Self>> {
        let (mut found, mut at) = (Vec::new(), HEADER.len());
        for line in text.strip_prefix(HEADER)?.split_inclusive('\n') {
            // If its writer had read more than there is before it, something is gone.
            let (_, settlement) = Self::from_line(line).filter(|(after, _)| *after <= at)?;
            at += line.len();
            found.push(settlement);
        }
        Some(found)
    }
}

/// A time as the clock of this crate writes it, on a day that there is.
pub(crate) fn is_time(text: &str) -> bool {
    let Some(day) = utc_day(text) else {
        return false;
    };
    let part = |from: usize, to: usize| day[from..to].parse::<u32>().unwrap_or_default();
    let (year, month) = (part(0, 4), part(5, 7));
    let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 => 28 + u32::from(is_leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    // The engine takes the beginning of 1970 for no time at all.
    year > 1970 && part(8, 10) <= last
}

/// `pull/7/review/12/commit/<commit>`, and no other way to write it.
fn is_reference(text: &str) -> bool {
    let parts: Vec<&str> = text.split('/').collect();
    let ["pull", pull, "review", review, "commit", commit] = parts[..] else {
        return false;
    };
    is_number(pull) && is_number(review) && is_commit(commit)
}

/// Written the way a number is printed, and not zero.
pub(crate) fn is_number(text: &str) -> bool {
    let number = text.parse::<u64>().ok().filter(|number| *number > 0);
    number.is_some_and(|number| number.to_string() == text)
}

pub(crate) fn is_commit(text: &str) -> bool {
    let is_hex = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    text.len() == 40 && text.bytes().all(is_hex)
}
