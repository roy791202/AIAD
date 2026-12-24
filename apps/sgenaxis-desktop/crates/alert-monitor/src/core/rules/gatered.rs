//! Gate-red rule: `main` CI red after a merged PR means something leaked past GATE.
use crate::core::rules::owner_match::infer_owner;
use crate::core::snapshot::{MainCi, PullRequestSignal, SignalSnapshot};
use crate::core::verdict::{FixCardLevel, FixCardLight, FixCardVerdict, OwnerInference};

/// One FIX card verdict per leaked PR. An open PR's failing CI is the normal dev loop, not a leak.
/// Deduplication against existing FIX cards belongs to the app layer.
pub fn judge_gate_red(snapshot: &SignalSnapshot) -> Vec<FixCardVerdict> {
    snapshot
        .pull_requests
        .iter()
        .filter(|pr| pr.merged_to_main && pr.main_ci == MainCi::Red)
        .map(|pr| fix_card(pr, infer_owner(&pr.branch, &snapshot.owner_claims)))
        .collect()
}

fn fix_card(pr: &PullRequestSignal, owner: OwnerInference) -> FixCardVerdict {
    let run = match &pr.main_ci_run_url {
        Some(url) => format!("CI run: {url}"),
        None => "CI run link unavailable".to_string(),
    };
    let mut note = format!("gate-red PR: {}; {run}", pr.url);
    if owner == OwnerInference::Unresolved {
        note.push_str("; owner unresolved: left unset, assign manually");
    }
    FixCardVerdict {
        pr_number: pr.number,
        level: FixCardLevel::Task,
        light: FixCardLight::Red,
        owner,
        reason: format!("gate-red: main CI is red after merging PR #{}", pr.number),
        note,
    }
}

#[cfg(test)]
mod tests {
    use crate::core::judge;
    use crate::core::snapshot::{MainCi, OwnerClaim, PullRequestSignal, SignalSnapshot};
    use crate::core::verdict::{FixCardLevel, FixCardLight, OwnerInference};

    const PR_URL: &str = "https://github.example/o/r/pull/7";
    const RUN_URL: &str = "https://github.example/o/r/actions/runs/99";

    fn snap(merged_to_main: bool, main_ci: MainCi) -> SignalSnapshot {
        SignalSnapshot {
            pull_requests: vec![PullRequestSignal {
                number: 7,
                branch: "feature/x".into(),
                url: PR_URL.into(),
                merged_to_main,
                main_ci,
                main_ci_run_url: Some(RUN_URL.into()),
            }],
            owner_claims: vec![OwnerClaim {
                branch: "feature/x".into(),
                owner: "alice".into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn s_alert_03_1_merged_main_red_opens_fix_card() {
        let out = judge(&snap(true, MainCi::Red));
        assert!(!out.is_empty());
        assert_eq!(out.fix_cards.len(), 1);
        let fix = &out.fix_cards[0];
        assert_eq!(fix.pr_number, 7);
        assert_eq!(fix.level, FixCardLevel::Task);
        assert_eq!(fix.light, FixCardLight::Red);
        assert_eq!(fix.owner, OwnerInference::Known("alice".into()));
        assert!(fix.reason.contains("gate-red"));
        assert!(fix.note.contains(PR_URL));
        assert!(fix.note.contains(RUN_URL));

        // No ownership evidence: still a card, owner unset and flagged.
        let mut unknown = snap(true, MainCi::Red);
        unknown.owner_claims.clear();
        unknown.pull_requests[0].main_ci_run_url = None;
        let out = judge(&unknown);
        let fix = &out.fix_cards[0];
        assert_eq!(fix.owner, OwnerInference::Unresolved);
        assert!(fix.note.contains("owner unresolved"));
        assert!(fix.note.contains(PR_URL));
        assert!(fix.note.contains("CI run link unavailable"));
    }

    #[test]
    fn s_alert_03_judge_runs_gatered_rule() {
        let snapshot = snap(true, MainCi::Red);
        let verdicts = judge(&snapshot);
        assert_eq!(verdicts.fix_cards, super::judge_gate_red(&snapshot));
        assert_eq!(verdicts.fix_cards.len(), 1);
        assert!(!verdicts.is_empty());
    }

    #[test]
    fn s_alert_03_3_open_pr_failing_is_not_gate_red() {
        assert!(judge(&snap(false, MainCi::Red)).is_empty());
        for ci in [MainCi::Unknown, MainCi::Running, MainCi::Green] {
            assert!(judge(&snap(true, ci)).is_empty(), "{ci:?}");
        }
        // Control: among a mix, only the merged red PR leaks.
        let mut mixed = snap(false, MainCi::Red);
        let mut merged = snap(true, MainCi::Red).pull_requests.remove(0);
        merged.number = 8;
        mixed.pull_requests.push(merged);
        let numbers: Vec<u64> = judge(&mixed)
            .fix_cards
            .iter()
            .map(|f| f.pr_number)
            .collect();
        assert_eq!(numbers, vec![8]);
    }
}
