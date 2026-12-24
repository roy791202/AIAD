//! run-tick: read cards → judge (core) → stage Yellow/Red through the narrow
//! port → commit once. A card already at that light (or Red) is not touched.
use crate::core::snapshot::{CardStatus, SignalSnapshot, WatchedCard};
use crate::core::verdict::{Light, Verdict};
use crate::core::{judge, TickVerdicts};
use crate::ports::{
    BoardReadPort, BoardWritePort, CardView, ClockPort, PortError, ThresholdConfigPort,
    WritableLight,
};

/// A card the tick could not judge or write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardIssue {
    pub card_id: String,
    pub message: String,
}

/// Result of one tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickOutcome {
    pub verdicts: TickVerdicts,
    /// Watched cards left unjudged (e.g. unreadable `updatedAt`).
    pub skipped: Vec<CardIssue>,
    /// Verdicts that could not be written.
    pub errors: Vec<CardIssue>,
    /// Housekeeping problems that did not stop the tick.
    pub warnings: Vec<String>,
    /// The whole tick could not run.
    pub failure: Option<PortError>,
}

impl TickOutcome {
    /// Skipped cards are reported but do not fail the tick.
    pub fn is_success(&self) -> bool {
        self.failure.is_none() && self.errors.is_empty()
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Epoch seconds of `YYYY-MM-DDTHH:MM[:SS[.f]](Z|±HH:MM)`, the shape the board
/// validator accepts. The offset is required; anything else is `None`.
pub fn parse_rfc3339(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> {
        b.get(from..from + len)?.iter().try_fold(0i64, |n, c| {
            c.is_ascii_digit().then(|| n * 10 + i64::from(c - b'0'))
        })
    };
    let is = |at: usize, c: u8| (b.get(at) == Some(&c)).then_some(());
    let (y, mo, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (h, mi) = (num(11, 2)?, num(14, 2)?);
    is(4, b'-')?;
    is(7, b'-')?;
    is(10, b'T')?;
    is(13, b':')?;
    let mut i = 16;
    let mut s = 0;
    if b.get(i) == Some(&b':') {
        s = num(i + 1, 2)?;
        i += 3;
        if b.get(i) == Some(&b'.') {
            let digits = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if digits == 0 {
                return None;
            }
            i += 1 + digits;
        }
    }
    let offset = match b.get(i..)? {
        [b'Z'] => 0,
        [sign @ (b'+' | b'-'), _, _, b':', _, _] => {
            let (oh, om) = (num(i + 1, 2)?, num(i + 4, 2)?);
            if oh > 23 || om > 59 {
                return None;
            }
            let secs = oh * 3600 + om * 60;
            if *sign == b'-' {
                -secs
            } else {
                secs
            }
        }
        _ => return None,
    };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let month_len = match mo {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if d < 1 || d > month_len || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s - offset)
}

/// Statuses whose age matters; which of them are flagged is the core rule's call.
fn aged_status(status: &str) -> Option<CardStatus> {
    match status {
        "In Progress" => Some(CardStatus::InProgress),
        "In Review" => Some(CardStatus::InReview),
        "In QA" => Some(CardStatus::InQA),
        _ => None,
    }
}

/// Run one tick against injected ports. If the board changes under the tick,
/// it is read and judged once more; a second conflict waits for the next tick.
pub fn run_tick(
    read: &dyn BoardReadPort,
    write: &mut dyn BoardWritePort,
    clock: &dyn ClockPort,
    thresholds: &dyn ThresholdConfigPort,
) -> TickOutcome {
    let mut warnings = Vec::new();
    for _ in 0..2 {
        let (mut out, conflict) = attempt(read, write, clock, thresholds);
        warnings.append(&mut out.warnings);
        if !conflict {
            out.warnings = warnings;
            return out;
        }
    }
    TickOutcome {
        warnings,
        failure: Some(PortError::Rejected(
            "board changed again; left for the next tick".into(),
        )),
        ..TickOutcome::default()
    }
}

/// One read-judge-commit pass; the flag says the board changed before the write.
fn attempt(
    read: &dyn BoardReadPort,
    write: &mut dyn BoardWritePort,
    clock: &dyn ClockPort,
    thresholds: &dyn ThresholdConfigPort,
) -> (TickOutcome, bool) {
    let mut out = TickOutcome::default();
    let Some(now) = parse_rfc3339(&clock.now_rfc3339()) else {
        out.failure = Some(PortError::Rejected("clock time is not RFC 3339".into()));
        return (out, false);
    };
    let cards = match read.cards() {
        Ok(cards) => cards,
        Err(e) => {
            out.failure = Some(e);
            return (out, false);
        }
    };

    let mut watched = Vec::new();
    for card in &cards {
        let Some(status) = aged_status(&card.status) else {
            continue;
        };
        let Some(updated) = parse_rfc3339(&card.updated_at) else {
            out.skipped.push(CardIssue {
                card_id: card.id.clone(),
                message: "updatedAt is not an RFC 3339 time with offset".into(),
            });
            continue;
        };
        watched.push(WatchedCard {
            id: card.id.clone(),
            status,
            // A future `updatedAt` counts as age 0.
            age_minutes: u64::try_from(now.saturating_sub(updated)).unwrap_or(0) / 60,
            thresholds: thresholds.thresholds(status),
        });
    }

    #[allow(clippy::needless_update)] // later signals add fields to the snapshot
    let snapshot = SignalSnapshot {
        cards: watched,
        ..Default::default()
    };
    out.verdicts = judge(&snapshot);
    for verdict in &out.verdicts.verdicts {
        #[allow(clippy::single_match)] // more verdict kinds arrive with later tasks
        match verdict {
            Verdict::SetLight {
                card_id,
                light,
                reason,
            } => {
                if let Err(e) = apply_light(write, &cards, card_id, *light, reason) {
                    out.errors.push(CardIssue {
                        card_id: card_id.clone(),
                        message: e.to_string(),
                    });
                }
            }
            // Other verdict kinds are written by their own tasks.
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
    let report = write.commit();
    out.errors.extend(
        report
            .rejected
            .into_iter()
            .map(|(card_id, message)| CardIssue { card_id, message }),
    );
    out.warnings = report.warnings;
    out.failure = report.failure;
    (out, report.conflict)
}

fn apply_light(
    write: &mut dyn BoardWritePort,
    cards: &[CardView],
    card_id: &str,
    light: Light,
    reason: &str,
) -> Result<(), PortError> {
    let light = match light {
        Light::Yellow => WritableLight::Yellow,
        Light::Red => WritableLight::Red,
    };
    // Same colour or a downgrade: leave the card, and whoever's reason, alone.
    let settled =
        |c: &CardView| c.light == "Red" || (light == WritableLight::Yellow && c.light == "Yellow");
    // Judged per card object, so duplicate ids still reach the adapter's check.
    if cards.iter().filter(|c| c.id == card_id).all(settled) {
        return Ok(());
    }
    write.set_light(card_id, light, reason)?;
    write.append_note(card_id, reason)?;
    write.append_history(card_id, reason)
}
