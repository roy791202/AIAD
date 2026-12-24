//! Basic stall rule: In Progress / In Review / In QA cards past their warn/severe age.
use crate::core::snapshot::{CardStatus, SignalSnapshot};
use crate::core::verdict::{Light, Verdict};

fn is_watched(status: CardStatus) -> bool {
    matches!(
        status,
        CardStatus::InProgress | CardStatus::InReview | CardStatus::InQA
    )
}

/// Judge stalled cards. Pure: thresholds come from the snapshot; boundaries are inclusive.
/// Reasons are monitor-authored; card title/notes are never read.
pub fn judge_stall(snapshot: &SignalSnapshot) -> Vec<Verdict> {
    snapshot
        .cards
        .iter()
        .filter(|c| is_watched(c.status))
        .filter_map(|c| {
            let t = c.thresholds;
            let (light, limit, label) = if c.age_minutes >= t.severe_minutes {
                (Light::Red, t.severe_minutes, "severe")
            } else if c.age_minutes >= t.warn_minutes {
                (Light::Yellow, t.warn_minutes, "warn")
            } else {
                return None;
            };
            Some(Verdict::SetLight {
                card_id: c.id.clone(),
                light,
                reason: format!(
                    "stalled: no update for {} min (>= {} threshold {} min)",
                    c.age_minutes, label, limit
                ),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::snapshot::{Thresholds, WatchedCard};
    use crate::core::verdict::Light;

    // Owner 2026-12-20 Q2 thresholds (minutes) — injected via snapshot, never hard-coded in the rule.
    const IN_PROGRESS: Thresholds = Thresholds {
        warn_minutes: 120,
        severe_minutes: 240,
    };
    const REVIEW_QA: Thresholds = Thresholds {
        warn_minutes: 240,
        severe_minutes: 720,
    };

    fn card(id: &str, status: CardStatus, age: u64, t: Thresholds) -> WatchedCard {
        WatchedCard {
            id: id.into(),
            status,
            age_minutes: age,
            thresholds: t,
        }
    }

    fn snap(cards: Vec<WatchedCard>) -> SignalSnapshot {
        SignalSnapshot {
            cards,
            ..Default::default()
        }
    }

    fn light_of(v: &Verdict) -> (&str, Light, &str) {
        match v {
            Verdict::SetLight {
                card_id,
                light,
                reason,
            } => (card_id, *light, reason),
        }
    }

    #[test]
    fn s_alert_01_1_in_progress_past_warn_yields_yellow() {
        let out = judge_stall(&snap(vec![card(
            "T-1",
            CardStatus::InProgress,
            150,
            IN_PROGRESS,
        )]));
        assert_eq!(out.len(), 1);
        let (id, light, reason) = light_of(&out[0]);
        assert_eq!(id, "T-1");
        assert_eq!(light, Light::Yellow);
        assert!(!reason.is_empty());
    }

    #[test]
    fn s_alert_01_2_past_severe_yields_red() {
        let out = judge_stall(&snap(vec![card(
            "T-1",
            CardStatus::InProgress,
            300,
            IN_PROGRESS,
        )]));
        assert_eq!(out.len(), 1);
        let (id, light, reason) = light_of(&out[0]);
        assert_eq!(id, "T-1");
        assert_eq!(light, Light::Red);
        assert!(!reason.is_empty());
    }

    #[test]
    fn s_alert_01_3_fresh_card_is_quiet() {
        let out = judge_stall(&snap(vec![card(
            "T-1",
            CardStatus::InProgress,
            30,
            IN_PROGRESS,
        )]));
        assert!(out.is_empty());
    }

    #[test]
    fn s_alert_01_4_only_in_progress_and_in_review_watched() {
        let big = 100_000;
        let out = judge_stall(&snap(vec![
            card("A", CardStatus::InProgress, big, IN_PROGRESS),
            card("B", CardStatus::InReview, big, REVIEW_QA),
            card("C", CardStatus::Todo, big, IN_PROGRESS),
            card("D", CardStatus::Backlog, big, IN_PROGRESS),
            card("E", CardStatus::Done, big, IN_PROGRESS),
        ]));
        let ids: Vec<&str> = out.iter().map(|v| light_of(v).0).collect();
        assert_eq!(ids, vec!["A", "B"]);
        // In QA is also watched (Owner Q2 scope).
        let qa = judge_stall(&snap(vec![card("Q", CardStatus::InQA, big, REVIEW_QA)]));
        assert_eq!(qa.len(), 1);
    }

    #[test]
    fn s_alert_01_6_threshold_boundary() {
        let at = |age| {
            judge_stall(&snap(vec![card(
                "T-1",
                CardStatus::InProgress,
                age,
                IN_PROGRESS,
            )]))
        };
        assert!(at(119).is_empty(), "just-under warn is quiet");
        let exact = at(120);
        assert_eq!(exact.len(), 1);
        assert_eq!(
            light_of(&exact[0]).1,
            Light::Yellow,
            "exactly-warn is Yellow (inclusive)"
        );
        let over = at(121);
        assert_eq!(light_of(&over[0]).1, Light::Yellow);
        // severe boundary is inclusive too
        assert_eq!(light_of(&at(240)[0]).1, Light::Red);
        assert_eq!(light_of(&at(239)[0]).1, Light::Yellow);
    }

    #[test]
    fn s_alert_01_6_in_review_threshold_boundary() {
        let at = |age| {
            judge_stall(&snap(vec![card(
                "R-1",
                CardStatus::InReview,
                age,
                REVIEW_QA,
            )]))
        };
        assert!(at(239).is_empty(), "just-under warn(240) is quiet");
        assert_eq!(
            light_of(&at(240)[0]).1,
            Light::Yellow,
            "exactly warn is Yellow"
        );
        assert_eq!(
            light_of(&at(719)[0]).1,
            Light::Yellow,
            "just-under severe(720) is Yellow"
        );
        assert_eq!(light_of(&at(720)[0]).1, Light::Red, "exactly severe is Red");
    }

    #[test]
    fn s_alert_01_judge_runs_stall_rule() {
        let snapshot = snap(vec![card("T-1", CardStatus::InProgress, 150, IN_PROGRESS)]);
        let verdicts = crate::core::judge(&snapshot);
        assert_eq!(verdicts.verdicts, judge_stall(&snapshot));
        assert_eq!(verdicts.verdicts.len(), 1);
        assert_eq!(light_of(&verdicts.verdicts[0]).1, Light::Yellow);
    }
}
