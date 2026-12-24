//! Stall rule: In Progress / In Review / In QA cards past their warn/severe age, combined
//! with the PR/CI signal. Only these two signals are used (no session heartbeat).
use crate::core::snapshot::{CardStatus, PrCi, SignalSnapshot, Thresholds};
use crate::core::verdict::{Light, Verdict};

fn is_watched(status: CardStatus) -> bool {
    matches!(
        status,
        CardStatus::InProgress | CardStatus::InReview | CardStatus::InQA
    )
}

/// Outcome of combining age and PR/CI for one watched card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StallClass {
    Quiet,
    YellowSlow,
    YellowStalling,
    RedStuck,
    /// GitHub could not be read: leave the card as it is.
    Hold,
}

pub fn classify_stall(age_minutes: u64, thresholds: Thresholds, pr_ci: PrCi) -> StallClass {
    if age_minutes < thresholds.warn_minutes && age_minutes < thresholds.severe_minutes {
        return StallClass::Quiet;
    }
    match pr_ci {
        PrCi::Unavailable => StallClass::Hold,
        PrCi::Running => StallClass::YellowSlow,
        PrCi::NoProgress if age_minutes >= thresholds.severe_minutes => StallClass::RedStuck,
        PrCi::NoProgress => StallClass::YellowStalling,
    }
}

/// Judge stalled cards. Pure: thresholds come from the snapshot; boundaries are inclusive.
/// A card without a PR/CI entry is judged on age alone.
/// Reasons are monitor-authored; card title/notes are never read.
pub fn judge_stall(snapshot: &SignalSnapshot) -> Vec<Verdict> {
    snapshot
        .cards
        .iter()
        .filter(|c| is_watched(c.status))
        .filter_map(|c| {
            let t = c.thresholds;
            let pr_ci = snapshot.pr_ci.get(&c.id).copied();
            let class = classify_stall(c.age_minutes, t, pr_ci.unwrap_or(PrCi::NoProgress));
            let (light, kind) = match class {
                StallClass::Quiet | StallClass::Hold => return None,
                StallClass::YellowSlow => (Light::Yellow, "slow, CI still running"),
                StallClass::YellowStalling => (Light::Yellow, "stalled: no PR/CI progress"),
                StallClass::RedStuck => (Light::Red, "stalled: stuck, no PR/CI progress"),
            };
            let (limit, label) = if c.age_minutes >= t.severe_minutes {
                (t.severe_minutes, "severe")
            } else {
                (t.warn_minutes, "warn")
            };
            let age = format!(
                "no update for {} min (>= {} threshold {} min)",
                c.age_minutes, label, limit
            );
            Some(Verdict::SetLight {
                card_id: c.id.clone(),
                light,
                // Without a signal, claim nothing about PR/CI.
                reason: match pr_ci {
                    Some(_) => format!("{kind}: {age}"),
                    None => format!("stalled: {age}"),
                },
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

    fn with_pr_ci(id: &str, age: u64, t: Thresholds, pr_ci: PrCi) -> SignalSnapshot {
        let mut s = snap(vec![card(id, CardStatus::InProgress, age, t)]);
        s.pr_ci.insert(id.into(), pr_ci);
        s
    }

    #[test]
    fn s_alert_02_1_stale_no_progress_is_red() {
        let out = judge_stall(&with_pr_ci("T-1", 300, IN_PROGRESS, PrCi::NoProgress));
        assert_eq!(out.len(), 1);
        let (id, light, reason) = light_of(&out[0]);
        assert_eq!(id, "T-1");
        assert_eq!(light, Light::Red);
        assert!(reason.contains("stuck"), "{reason}");
        assert!(reason.contains("no PR/CI progress"), "{reason}");
    }

    #[test]
    fn s_alert_02_2_stale_but_ci_running_is_slow_not_red() {
        // Past warn, exactly severe and far past severe: never more than Yellow.
        for age in [150, 240, 100_000] {
            let out = judge_stall(&with_pr_ci("T-1", age, IN_PROGRESS, PrCi::Running));
            assert_eq!(out.len(), 1, "age {age}");
            let (_, light, reason) = light_of(&out[0]);
            assert_eq!(light, Light::Yellow, "age {age}");
            assert!(reason.contains("slow"), "{reason}");
            assert!(reason.contains("CI still running"), "{reason}");
            assert!(!reason.contains("stuck"), "{reason}");
        }
    }

    #[test]
    fn s_alert_02_3_two_signals_combine() {
        use PrCi::{NoProgress, Running, Unavailable};
        use StallClass::{Hold, Quiet, RedStuck, YellowSlow, YellowStalling};
        let (within, past_warn, past_severe) = (30, 150, 300);
        for (age, pr_ci, class, light) in [
            (within, Running, Quiet, None),
            (within, NoProgress, Quiet, None),
            (past_warn, Running, YellowSlow, Some(Light::Yellow)),
            (past_warn, NoProgress, YellowStalling, Some(Light::Yellow)),
            (past_severe, NoProgress, RedStuck, Some(Light::Red)),
            (past_severe, Running, YellowSlow, Some(Light::Yellow)),
            (past_severe, Unavailable, Hold, None),
            // Unreadable GitHub is never turned into a judgement, at any stale age.
            (past_warn, Unavailable, Hold, None),
            (within, Unavailable, Quiet, None),
        ] {
            let row = format!("age {age}, {pr_ci:?}");
            assert_eq!(classify_stall(age, IN_PROGRESS, pr_ci), class, "{row}");
            let out = judge_stall(&with_pr_ci("T-1", age, IN_PROGRESS, pr_ci));
            assert_eq!(out.first().map(|v| light_of(v).1), light, "{row}");
        }
    }

    #[test]
    fn s_alert_02_4_thresholds_configurable() {
        for t in [IN_PROGRESS, REVIEW_QA] {
            let (warn, severe) = (t.warn_minutes, t.severe_minutes);
            for (age, class) in [
                (warn - 1, StallClass::Quiet),
                (warn, StallClass::YellowStalling),
                (severe - 1, StallClass::YellowStalling),
                (severe, StallClass::RedStuck),
            ] {
                assert_eq!(
                    classify_stall(age, t, PrCi::NoProgress),
                    class,
                    "warn {warn}, severe {severe}, age {age}"
                );
            }
        }
    }

    #[test]
    fn s_alert_02_signal_applies_only_to_its_own_card() {
        let mut s = snap(vec![
            card("A", CardStatus::InProgress, 300, IN_PROGRESS),
            card("B", CardStatus::InProgress, 300, IN_PROGRESS),
        ]);
        s.pr_ci.insert("A".into(), PrCi::Unavailable);
        let out = judge_stall(&s);
        assert_eq!(out.len(), 1);
        assert_eq!(light_of(&out[0]).0, "B");
        assert_eq!(light_of(&out[0]).1, Light::Red);
    }

    #[test]
    fn s_alert_02_judge_applies_pr_ci_signal() {
        let running = with_pr_ci("T-1", 300, IN_PROGRESS, PrCi::Running);
        let verdicts = crate::core::judge(&running);
        assert_eq!(verdicts.verdicts.len(), 1);
        assert_eq!(light_of(&verdicts.verdicts[0]).1, Light::Yellow);
        let unreadable = with_pr_ci("T-1", 300, IN_PROGRESS, PrCi::Unavailable);
        assert!(crate::core::judge(&unreadable).is_empty());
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
