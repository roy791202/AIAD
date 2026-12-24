//! Escalation rule: which Red cards reached a no-retry position and need a person.
use crate::core::snapshot::{EscalationCandidate, PrCi, SignalSnapshot};
use crate::core::verdict::{Escalation, EscalationGap, EscalationKey, MissingData, NoRetryCause};

/// Returns from review/QA that stop counting as transient.
const REPEATED_RETURNS: u32 = 2;

/// Candidates to push, and candidates that could not be decided. Pushing at most once
/// per [`EscalationKey`] is the app layer's job.
pub fn judge_escalations(snapshot: &SignalSnapshot) -> (Vec<Escalation>, Vec<EscalationGap>) {
    let mut push = Vec::new();
    let mut gaps = Vec::new();
    for card in &snapshot.escalation_candidates {
        match judge_one(card, snapshot.escalate_after_red_minutes) {
            Ok(Some(escalation)) => push.push(escalation),
            Ok(None) => {}
            Err(missing) => gaps.push(EscalationGap {
                card_id: card.card_id.clone(),
                missing,
            }),
        }
    }
    (push, gaps)
}

/// `Ok(None)`: no need to escalate. `Err`: cannot tell. The checks are in priority order.
fn judge_one(
    card: &EscalationCandidate,
    after_red_minutes: Option<u64>,
) -> Result<Option<Escalation>, MissingData> {
    if !card.is_red {
        return Ok(None);
    }
    let red = card.red.ok_or(MissingData::RedStart)?;
    if red.minutes < after_red_minutes.ok_or(MissingData::RedThreshold)? {
        return Ok(None);
    }
    // A CI run in flight may still clear the card: wait for its result.
    if card.pr_ci == PrCi::Running {
        return Ok(None);
    }

    let mut causes = Vec::new();
    let mut words = Vec::new();
    if card.reslice_required {
        causes.push(NoRetryCause::ResliceRequired);
        words.push("marked RESLICE_REQUIRED".to_string());
    }
    if card.returned_count >= REPEATED_RETURNS {
        causes.push(NoRetryCause::ReturnedRepeatedly);
        words.push(format!("returned {} times", card.returned_count));
    }
    let stale = card.idle.map(|i| i.minutes >= i.severe_minutes);
    if let (Some(idle), PrCi::NoProgress, Some(false)) = (card.idle, card.pr_ci, card.pr_rebasable)
    {
        if idle.minutes >= idle.severe_minutes {
            causes.push(NoRetryCause::Zombie);
            words.push(format!(
                "zombie: no progress for {} min (>= severe {} min), no PR/CI activity, \
                 nothing to rebase",
                idle.minutes, idle.severe_minutes
            ));
        }
    }

    if causes.is_empty() {
        // Not a zombie for certain, or a fact needed to tell is unknown.
        return match (stale, card.pr_rebasable, card.pr_ci) {
            (Some(false), _, _) | (_, Some(true), _) => Ok(None),
            (_, _, PrCi::Unavailable) => Err(MissingData::CiStatus),
            (_, None, _) => Err(MissingData::Rebasability),
            _ => Err(MissingData::IdleTime),
        };
    }
    Ok(Some(Escalation {
        key: EscalationKey {
            card_id: card.card_id.clone(),
            red_entered_at_epoch_secs: red.entered_at_epoch_secs,
        },
        causes,
        reason: format!(
            "no retry position, Red for {} min: {}",
            red.minutes,
            words.join("; ")
        ),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::judge;
    use crate::core::snapshot::{EscalationCandidate, IdleAge, PrCi, RedSpell};
    use crate::core::verdict::{EscalationKey, MissingData, NoRetryCause};

    const MIN_RED: u64 = 60;
    const SEVERE: u64 = 240;
    const ENTERED: i64 = 1_800_000_000;

    /// Red long enough, CI quiet, nothing to rebase, but no no-retry condition.
    fn card() -> EscalationCandidate {
        EscalationCandidate {
            card_id: "T-1".into(),
            is_red: true,
            red: Some(RedSpell {
                entered_at_epoch_secs: ENTERED,
                minutes: MIN_RED,
            }),
            pr_ci: PrCi::NoProgress,
            pr_rebasable: Some(false),
            returned_count: 0,
            reslice_required: false,
            idle: Some(IdleAge {
                minutes: SEVERE - 1,
                severe_minutes: SEVERE,
            }),
        }
    }

    fn with(change: impl FnOnce(&mut EscalationCandidate)) -> EscalationCandidate {
        let mut c = card();
        change(&mut c);
        c
    }

    fn zombie(c: &mut EscalationCandidate) {
        c.idle = Some(IdleAge {
            minutes: SEVERE,
            severe_minutes: SEVERE,
        });
    }

    fn snap(cards: Vec<EscalationCandidate>) -> SignalSnapshot {
        SignalSnapshot {
            escalation_candidates: cards,
            escalate_after_red_minutes: Some(MIN_RED),
            ..Default::default()
        }
    }

    #[derive(Debug, PartialEq)]
    enum Out {
        Push(Vec<NoRetryCause>),
        Quiet,
        Gap(MissingData),
    }

    fn outcome(c: EscalationCandidate) -> Out {
        let (mut push, mut gaps) = judge_escalations(&snap(vec![c]));
        assert!(push.len() + gaps.len() <= 1);
        match (push.pop(), gaps.pop()) {
            (Some(e), _) => Out::Push(e.causes),
            (None, Some(g)) => Out::Gap(g.missing),
            (None, None) => Out::Quiet,
        }
    }

    #[test]
    fn s_alert_04_3_retryable_vs_no_retry() {
        use NoRetryCause::{ResliceRequired, ReturnedRepeatedly, Zombie};
        let push = |cause| Out::Push(vec![cause]);

        // The five rows of the Scenario Outline.
        assert_eq!(outcome(with(|c| c.pr_ci = PrCi::Running)), Out::Quiet);
        assert_eq!(outcome(with(|c| c.pr_rebasable = Some(true))), Out::Quiet);
        assert_eq!(
            outcome(with(|c| c.returned_count = 2)),
            push(ReturnedRepeatedly)
        );
        assert_eq!(outcome(with(zombie)), push(Zombie));
        assert_eq!(
            outcome(with(|c| c.reslice_required = true)),
            push(ResliceRequired)
        );

        // First return is transient; so is a Red card with no condition at all.
        assert_eq!(outcome(with(|c| c.returned_count = 1)), Out::Quiet);
        assert_eq!(outcome(card()), Out::Quiet);

        // Red for 59 minutes is too early, 60 is enough.
        let red_for = |minutes| {
            outcome(with(|c| {
                c.reslice_required = true;
                c.red = Some(RedSpell {
                    entered_at_epoch_secs: ENTERED,
                    minutes,
                });
            }))
        };
        assert_eq!(red_for(59), Out::Quiet);
        assert_eq!(red_for(60), push(ResliceRequired));

        // Unknown facts are reported as a gap, never pushed.
        assert_eq!(
            outcome(with(|c| {
                c.reslice_required = true;
                c.red = None;
            })),
            Out::Gap(MissingData::RedStart)
        );
        for (change, missing) in [
            (
                (|c: &mut EscalationCandidate| c.pr_ci = PrCi::Unavailable)
                    as fn(&mut EscalationCandidate),
                MissingData::CiStatus,
            ),
            (|c| c.pr_rebasable = None, MissingData::Rebasability),
            (|c| c.idle = None, MissingData::IdleTime),
        ] {
            let got = outcome(with(|c| {
                zombie(c);
                change(c);
            }));
            assert_eq!(got, Out::Gap(missing));
        }
        let mut no_threshold = snap(vec![with(|c| c.reslice_required = true)]);
        no_threshold.escalate_after_red_minutes = None;
        let (pushed, gaps) = judge_escalations(&no_threshold);
        assert!(pushed.is_empty());
        assert_eq!(gaps[0].missing, MissingData::RedThreshold);

        // The threshold comes from the input.
        let mut later = snap(vec![with(|c| c.reslice_required = true)]);
        later.escalate_after_red_minutes = Some(61);
        assert!(judge_escalations(&later).0.is_empty());

        // The reason names every cause in words.
        let all = with(|c| {
            zombie(c);
            c.reslice_required = true;
            c.returned_count = 3;
        });
        let (pushed, _) = judge_escalations(&snap(vec![all]));
        assert_eq!(
            pushed[0].causes,
            vec![ResliceRequired, ReturnedRepeatedly, Zombie]
        );
        for part in [
            "RESLICE_REQUIRED",
            "returned 3 times",
            "zombie",
            "Red for 60 min",
        ] {
            assert!(pushed[0].reason.contains(part), "{}", pushed[0].reason);
        }
    }

    #[test]
    fn s_alert_04_3_every_combination_follows_the_priority_order() {
        use NoRetryCause::{ResliceRequired, ReturnedRepeatedly, Zombie};
        let spell = |minutes| {
            Some(RedSpell {
                entered_at_epoch_secs: ENTERED,
                minutes,
            })
        };
        let idle = |minutes| {
            Some(IdleAge {
                minutes,
                severe_minutes: SEVERE,
            })
        };
        let mut seen = 0;
        for is_red in [false, true] {
            for red in [None, spell(59), spell(60)] {
                for pr_ci in [PrCi::NoProgress, PrCi::Running, PrCi::Unavailable] {
                    for pr_rebasable in [None, Some(false), Some(true)] {
                        for returned_count in [0, 1, 2] {
                            for reslice_required in [false, true] {
                                for idle in [None, idle(SEVERE - 1), idle(SEVERE)] {
                                    let c = EscalationCandidate {
                                        card_id: "T-1".into(),
                                        is_red,
                                        red,
                                        pr_ci,
                                        pr_rebasable,
                                        returned_count,
                                        reslice_required,
                                        idle,
                                    };
                                    let stale = idle.map(|i| i.minutes >= SEVERE);
                                    let is_zombie = stale == Some(true)
                                        && pr_ci == PrCi::NoProgress
                                        && pr_rebasable == Some(false);
                                    let mut causes = Vec::new();
                                    if reslice_required {
                                        causes.push(ResliceRequired);
                                    }
                                    if returned_count >= 2 {
                                        causes.push(ReturnedRepeatedly);
                                    }
                                    if is_zombie {
                                        causes.push(Zombie);
                                    }
                                    let expected = if !is_red {
                                        Out::Quiet
                                    } else if red.is_none() {
                                        Out::Gap(MissingData::RedStart)
                                    } else if red == spell(59) || pr_ci == PrCi::Running {
                                        Out::Quiet
                                    } else if !causes.is_empty() {
                                        Out::Push(causes)
                                    } else if stale == Some(false) || pr_rebasable == Some(true) {
                                        Out::Quiet
                                    } else if pr_ci == PrCi::Unavailable {
                                        Out::Gap(MissingData::CiStatus)
                                    } else if pr_rebasable.is_none() {
                                        Out::Gap(MissingData::Rebasability)
                                    } else {
                                        Out::Gap(MissingData::IdleTime)
                                    };
                                    assert_eq!(outcome(c.clone()), expected, "{c:?}");
                                    seen += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(seen, 972);
    }

    #[test]
    fn s_alert_04_6_cleared_then_reentered_may_reescalate() {
        let key = |c: EscalationCandidate| judge_escalations(&snap(vec![c])).0[0].key.clone();
        let spell = |entered_at_epoch_secs, minutes| {
            with(|c| {
                c.reslice_required = true;
                c.red = Some(RedSpell {
                    entered_at_epoch_secs,
                    minutes,
                });
            })
        };
        let first = key(spell(ENTERED, 60));
        assert_eq!(
            first,
            EscalationKey {
                card_id: "T-1".into(),
                red_entered_at_epoch_secs: ENTERED,
            }
        );
        assert_eq!(first.to_string(), "T-1@1800000000");

        // Same stretch, later tick, different cause: the same event.
        let mut same = spell(ENTERED, 500);
        same.reslice_required = false;
        same.returned_count = 2;
        assert_eq!(key(same), first);

        // Cleared out of Red: nothing to push.
        let cleared = with(|c| {
            c.is_red = false;
            c.red = None;
            c.reslice_required = true;
        });
        assert_eq!(outcome(cleared), Out::Quiet);

        // Red again: a new event. Another card is another event too.
        assert_ne!(key(spell(ENTERED + 3600, 60)), first);
        let mut other = spell(ENTERED, 60);
        other.card_id = "T-2".into();
        assert_ne!(key(other), first);
    }

    #[test]
    fn s_alert_04_judge_runs_escalate_rule() {
        let snapshot = snap(vec![
            with(|c| c.reslice_required = true),
            with(|c| {
                c.card_id = "T-2".into();
                c.red = None;
            }),
        ]);
        let verdicts = judge(&snapshot);
        let (escalations, gaps) = judge_escalations(&snapshot);
        assert_eq!(verdicts.escalations, escalations);
        assert_eq!(verdicts.escalation_gaps, gaps);
        assert_eq!((verdicts.escalations.len(), gaps.len()), (1, 1));
        assert!(!verdicts.is_empty());
    }
}
