//! run-tick: read cards → read PR/CI for the stale ones → judge (core) → stage
//! Yellow/Red through the narrow port → commit once → record monitor state.
//! Whether a verdict still changes a card is `converge`'s call alone. It needs only
//! the light on the board, so a restart or a lost monitor state repeats nothing.
//!
//! A failed or impossible PR read is always entered as `PrCi::Unavailable`: a
//! missing entry would make the core judge that card on its age alone.
use crate::core::rules::converge::{converge, Convergence};
use crate::core::snapshot::{CardStatus, PrCi, SignalSnapshot, Thresholds, WatchedCard};
use crate::core::verdict::{Light, Verdict};
use crate::core::{judge, TickVerdicts};
use crate::ports::{
    BoardReadPort, BoardWritePort, CardView, CiState, ClockPort, GitHubStatusPort,
    MonitorStatePort, PortError, ThresholdConfigPort, WritableLight, MIN_GITHUB_BUDGET_SECONDS,
};
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

/// Longest one GitHub query may take, within what is left of the tick's budget.
pub(super) const QUERY_SECONDS: u64 = 30;
/// This many unclassified failures in a row count as an outage.
const UNCLASSIFIED_LIMIT: u32 = 3;

// Reasons are fixed text: nothing an external service said reaches a record.
const GITHUB_DOWN: &str = "GitHub unavailable";
const BUDGET_SPENT: &str = "GitHub query time budget used up";
const PR_UNREADABLE: &str = "GitHub pull request could not be read";
const PR_URL_NOT_OURS: &str =
    "GitHub not asked: prUrl is not a pull request of the configured repository";

/// A card the tick could not judge or write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardIssue {
    pub card_id: String,
    pub message: String,
}

/// Result of one tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickOutcome {
    /// Judgements of this tick. A card that was already Red is never among them:
    /// nothing could change it, so GitHub is not asked and it is not judged.
    pub verdicts: TickVerdicts,
    /// Watched cards left unjudged for a reason of their own (e.g. unreadable
    /// `updatedAt` or PR), or because the query budget ran out.
    pub skipped: Vec<CardIssue>,
    /// Verdicts that could not be written.
    pub errors: Vec<CardIssue>,
    /// Housekeeping problems that did not stop the tick.
    pub warnings: Vec<String>,
    /// Why GitHub as a whole could not be read this tick.
    pub degraded: Option<String>,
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
pub(super) fn aged_status(status: &str) -> Option<CardStatus> {
    match status {
        "In Progress" => Some(CardStatus::InProgress),
        "In Review" => Some(CardStatus::InReview),
        "In QA" => Some(CardStatus::InQA),
        _ => None,
    }
}

/// PR number of `url`, only if it is exactly a pull request of `repo`.
pub(super) fn pr_number(url: &str, repo: &str) -> Option<u64> {
    let (path, number) = url
        .strip_prefix("https://github.com/")?
        .split_once("/pull/")?;
    if repo.is_empty()
        || !path.eq_ignore_ascii_case(repo)
        || !number.bytes().all(|c| c.is_ascii_digit())
        // No zero and no leading zero.
        || number.starts_with('0')
    {
        return None;
    }
    // Within i64, the widest number GitHub's API can carry.
    number.parse::<i64>().ok()?.try_into().ok()
}

/// Why a card has no PR/CI signal.
#[derive(Debug, Clone, Copy)]
pub(super) enum Unread {
    /// This card's own problem: reported, GitHub is fine.
    Card(&'static str),
    /// GitHub as a whole: the tick is degraded.
    Outage(&'static str),
    /// The tick's query time ran out: degraded, and each card left is reported.
    Budget,
}

/// What GitHub says about a card's pull request.
#[derive(Debug, Clone, Copy)]
pub(super) struct PrSignal {
    pub ci: PrCi,
    /// It exists and is not merged, so somebody can still rebase it and try again.
    pub is_unmerged: bool,
}

/// What one tick learned from GitHub. It outlives a recompute, so each PR is
/// asked at most once, an outage stops all further queries and the time budget
/// is granted once.
pub(super) struct GitHubReads {
    by_pr: HashMap<u64, Result<PrSignal, &'static str>>,
    stopped: Option<Unread>,
    unclassified_in_a_row: u32,
    started: Option<i64>,
    budget_seconds: u64,
}

impl GitHubReads {
    fn new(clock: &dyn ClockPort, thresholds: &dyn ThresholdConfigPort) -> Self {
        Self {
            by_pr: HashMap::new(),
            stopped: None,
            unclassified_in_a_row: 0,
            started: parse_rfc3339(&clock.now_rfc3339()),
            budget_seconds: thresholds.github_budget_seconds(),
        }
    }

    /// For more questions of the tick that began at `started`. If it could not read
    /// GitHub, nothing more is asked.
    pub(super) fn after(
        started: Option<i64>,
        is_down: bool,
        thresholds: &dyn ThresholdConfigPort,
    ) -> Self {
        Self {
            by_pr: HashMap::new(),
            stopped: is_down.then_some(Unread::Outage(GITHUB_DOWN)),
            unclassified_in_a_row: 0,
            started,
            budget_seconds: thresholds.github_budget_seconds(),
        }
    }

    pub(super) fn seconds_left(&self, clock: &dyn ClockPort) -> u64 {
        let spent = self
            .started
            .zip(parse_rfc3339(&clock.now_rfc3339()))
            .and_then(|(from, now)| u64::try_from(now.saturating_sub(from)).ok())
            .unwrap_or(0);
        self.budget_seconds.saturating_sub(spent)
    }

    /// The card's PR/CI signal, or why it could not be read.
    fn signal(
        &mut self,
        github: &dyn GitHubStatusPort,
        clock: &dyn ClockPort,
        pr_url: Option<&str>,
    ) -> Result<PrCi, Unread> {
        self.pull(github, clock, pr_url).map(|pr| pr.ci)
    }

    pub(super) fn pull(
        &mut self,
        github: &dyn GitHubStatusPort,
        clock: &dyn ClockPort,
        pr_url: Option<&str>,
    ) -> Result<PrSignal, Unread> {
        let Some(url) = pr_url else {
            return Ok(PrSignal {
                ci: PrCi::NoProgress,
                is_unmerged: false,
            });
        };
        let number = pr_number(url, github.repo()).ok_or(Unread::Card(PR_URL_NOT_OURS))?;
        if let Some(known) = self.by_pr.get(&number) {
            return known.map_err(Unread::Card);
        }
        if let Some(why) = self.stopped {
            return Err(why);
        }
        let left = self.seconds_left(clock);
        if left == 0 {
            self.stopped = Some(Unread::Budget);
            return Err(Unread::Budget);
        }
        let limit = Duration::from_secs(left.min(QUERY_SECONDS));
        let answer = github.pr_status_within(number, limit);
        if !matches!(answer, Err(PortError::Unclassified(_))) {
            self.unclassified_in_a_row = 0;
        }
        let read = match answer {
            Ok(s) => Ok(PrSignal {
                ci: if s.checks_running || s.ci == CiState::Running {
                    PrCi::Running
                } else {
                    PrCi::NoProgress
                },
                is_unmerged: !s.pr_merged,
            }),
            Err(PortError::Rejected(_)) => Err(PR_UNREADABLE),
            Err(PortError::Unclassified(_)) => {
                self.unclassified_in_a_row += 1;
                if self.unclassified_in_a_row < UNCLASSIFIED_LIMIT {
                    Err(PR_UNREADABLE)
                } else {
                    return Err(self.stop());
                }
            }
            Err(PortError::Unavailable(_)) => return Err(self.stop()),
        };
        self.by_pr.insert(number, read);
        read.map_err(Unread::Card)
    }

    fn stop(&mut self) -> Unread {
        let why = Unread::Outage(GITHUB_DOWN);
        self.stopped = Some(why);
        why
    }
}

fn unusable_budget(thresholds: &dyn ThresholdConfigPort) -> Option<PortError> {
    (thresholds.github_budget_seconds() < MIN_GITHUB_BUDGET_SECONDS).then(|| {
        PortError::Rejected(format!(
            "invalid GitHub time budget: at least {MIN_GITHUB_BUDGET_SECONDS} seconds"
        ))
    })
}

fn unusable_threshold(thresholds: &dyn ThresholdConfigPort) -> Option<PortError> {
    [
        CardStatus::InProgress,
        CardStatus::InReview,
        CardStatus::InQA,
    ]
    .into_iter()
    .find(|status| {
        let Thresholds {
            warn_minutes,
            severe_minutes,
        } = thresholds.thresholds(*status);
        warn_minutes == 0 || warn_minutes >= severe_minutes
    })
    .map(|status| {
        PortError::Rejected(format!(
            "invalid threshold for {status:?}: need 0 < warn < severe"
        ))
    })
}

/// Run one tick against injected ports. If the board changes under the tick,
/// it is read and judged once more; a second conflict waits for the next tick.
pub fn run_tick(
    read: &dyn BoardReadPort,
    write: &mut dyn BoardWritePort,
    clock: &dyn ClockPort,
    thresholds: &dyn ThresholdConfigPort,
    github: &dyn GitHubStatusPort,
    state: &mut dyn MonitorStatePort,
) -> TickOutcome {
    let mut reads = GitHubReads::new(clock, thresholds);
    let mut warnings = Vec::new();
    let (mut out, mut conflict) = attempt(read, write, clock, thresholds, github, &mut reads);
    if conflict {
        warnings.append(&mut out.warnings);
        (out, conflict) = attempt(read, write, clock, thresholds, github, &mut reads);
    }
    warnings.append(&mut out.warnings);
    if conflict {
        out = TickOutcome {
            degraded: out.degraded,
            failure: Some(PortError::Rejected(
                "board changed again; left for the next tick".into(),
            )),
            ..TickOutcome::default()
        };
    }
    out.warnings = warnings;
    record_state(&mut out, &clock.now_rfc3339(), state);
    out
}

/// A degraded tick is not a success; a failed one records neither.
fn record_state(out: &mut TickOutcome, now: &str, state: &mut dyn MonitorStatePort) {
    let saved = match &out.degraded {
        Some(reason) => state.record_degraded_tick(now, reason),
        None if out.is_success() => state.record_success_tick(now),
        None => return,
    };
    if let Err(e) = saved {
        out.warnings.push(format!("monitor state not saved: {e}"));
    }
}

/// One read-judge-commit pass; the flag says the board changed before the write.
fn attempt(
    read: &dyn BoardReadPort,
    write: &mut dyn BoardWritePort,
    clock: &dyn ClockPort,
    thresholds: &dyn ThresholdConfigPort,
    github: &dyn GitHubStatusPort,
    reads: &mut GitHubReads,
) -> (TickOutcome, bool) {
    let mut out = TickOutcome::default();
    let Some(now) = parse_rfc3339(&clock.now_rfc3339()) else {
        out.failure = Some(PortError::Rejected("clock time is not RFC 3339".into()));
        return (out, false);
    };
    if let Some(e) = unusable_threshold(thresholds).or_else(|| unusable_budget(thresholds)) {
        out.failure = Some(e);
        return (out, false);
    }
    let cards = match read.cards() {
        Ok(cards) => cards,
        Err(e) => {
            out.failure = Some(e);
            return (out, false);
        }
    };

    let mut watched = Vec::new();
    let mut pr_ci = BTreeMap::new();
    let mut unread: Vec<&str> = Vec::new();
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
        if is_settled(card) {
            continue;
        }
        // A future `updatedAt` counts as age 0.
        let age_minutes = u64::try_from(now.saturating_sub(updated)).unwrap_or(0) / 60;
        let limits = thresholds.thresholds(status);
        if age_minutes >= limits.warn_minutes {
            let signal = reads
                .signal(github, clock, card.pr_url.as_deref())
                .unwrap_or_else(|why| {
                    let (card_problem, outage) = match why {
                        Unread::Card(m) => (Some(m), None),
                        Unread::Outage(m) => (None, Some(m)),
                        Unread::Budget => (Some(BUDGET_SPENT), Some(BUDGET_SPENT)),
                    };
                    if let Some(message) = card_problem {
                        out.skipped.push(CardIssue {
                            card_id: card.id.clone(),
                            message: message.into(),
                        });
                    }
                    if let Some(reason) = outage.filter(|r| !unread.contains(r)) {
                        unread.push(reason);
                    }
                    PrCi::Unavailable
                });
            pr_ci.insert(card.id.clone(), signal);
        }
        watched.push(WatchedCard {
            id: card.id.clone(),
            status,
            age_minutes,
            thresholds: limits,
        });
    }
    out.degraded = (!unread.is_empty()).then(|| unread.join("; "));

    let snapshot = SignalSnapshot {
        cards: watched,
        pr_ci,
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

/// The card's light as the core knows it; `None` for anything but Yellow or Red.
fn current_light(card: &CardView) -> Option<Light> {
    match card.light.as_str() {
        "Yellow" => Some(Light::Yellow),
        "Red" => Some(Light::Red),
        _ => None,
    }
}

/// Not even the most severe verdict would change this card.
fn is_settled(card: &CardView) -> bool {
    converge(current_light(card), Light::Red) == Convergence::Unchanged
}

fn apply_light(
    write: &mut dyn BoardWritePort,
    cards: &[CardView],
    card_id: &str,
    light: Light,
    reason: &str,
) -> Result<(), PortError> {
    // Judged per card object, so duplicate ids still reach the adapter's check.
    let unchanged = |c: &CardView| converge(current_light(c), light) == Convergence::Unchanged;
    if cards.iter().filter(|c| c.id == card_id).all(unchanged) {
        return Ok(());
    }
    let light = match light {
        Light::Yellow => WritableLight::Yellow,
        Light::Red => WritableLight::Red,
    };
    write.set_light(card_id, light, reason)?;
    write.append_note(card_id, reason)?;
    write.append_history(card_id, reason)
}
