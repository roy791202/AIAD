//! A FIX card for the merge that turned the CI of `main` red (PD-ALERT-FIXCARD-01).
//!
//! `main` is red as long as the latest commit with a conclusion failed. All failed commits
//! since the last one that passed are one event, and its first pull request gets the card,
//! once. Whatever could still turn out differently is left for the next check.
//!
//! The card is the only thing that is written. When `main` passes again it gets a note;
//! light and status stay for a person.
use crate::app::run_tick::{parse_rfc3339, GitHubReads, QUERY_SECONDS};
use crate::core::judge;
use crate::core::snapshot::{MainCi, OwnerClaim, PullRequestSignal, SignalSnapshot};
use crate::core::verdict::OwnerInference;
use crate::ports::{
    fix_card_id, BoardReadPort, BoardWritePort, CardView, ClockPort, FixCardPort, FixCardSpec,
    FixNote, KnownFixCard, MainCiPort, MainRun, MainRuns, MergedPull, PortError, RunResult,
    ThresholdConfigPort,
};
use std::time::Duration;

/// How the note about a `main` that passes again begins.
pub const RECOVERED: &str = "CI 已恢復";

pub struct FixCards<'a> {
    /// The whole board, also cards from before the baseline.
    pub read: &'a dyn BoardReadPort,
    pub write: &'a mut dyn BoardWritePort,
    pub known: &'a dyn FixCardPort,
    pub ci: &'a dyn MainCiPort,
    pub clock: &'a dyn ClockPort,
    pub thresholds: &'a dyn ThresholdConfigPort,
    /// `owner/name`.
    pub repo: &'a str,
    /// Epoch seconds; what was merged before is not followed.
    pub since: Option<i64>,
    /// When the check began (epoch seconds): the time for GitHub counts from there.
    pub began: Option<i64>,
    /// The check could not read GitHub already, so it is not asked again.
    pub is_github_down: bool,
}

#[derive(Debug, Default)]
pub struct FixCardOutcome {
    /// What was done, or why nothing was although `main` is red.
    pub messages: Vec<String>,
    pub warnings: Vec<String>,
    pub is_degraded: bool,
    pub failure: Option<PortError>,
}

/// What GitHub said, asked once.
type Answer = (Vec<MergedPull>, MainRuns);

/// Open the card, put those back that `board restore` took off, and note a recovery. If
/// the board changes meanwhile, it is read and judged once more.
pub fn fix_cards(mut with: FixCards) -> FixCardOutcome {
    let answer = ask(&with);
    for _ in 0..2 {
        let mut out = FixCardOutcome {
            is_degraded: answer.is_none(),
            ..FixCardOutcome::default()
        };
        match attempt(&mut with, answer.as_ref(), &mut out) {
            Ok(true) => return out,
            Ok(false) => {}
            Err(e) => {
                out.failure = Some(e);
                return out;
            }
        }
    }
    FixCardOutcome {
        is_degraded: answer.is_none(),
        failure: Some(PortError::Rejected(
            "board changed again; left for the next tick".into(),
        )),
        ..FixCardOutcome::default()
    }
}

/// `None` if any of it could not be read in the time of the check.
fn ask(with: &FixCards) -> Option<Answer> {
    if with.is_github_down {
        return None;
    }
    let reads = GitHubReads::after(with.began, false, with.thresholds);
    let limit = || {
        let left = reads.seconds_left(with.clock).min(QUERY_SECONDS);
        (left > 0).then(|| Duration::from_secs(left))
    };
    let pulls = with.ci.merged_pulls(limit()?).ok()?;
    let runs = with.ci.main_runs(limit()?).ok()?;
    Some((pulls, runs))
}

/// `Ok(false)` if the board changed before the write.
fn attempt(
    with: &mut FixCards,
    answer: Option<&Answer>,
    out: &mut FixCardOutcome,
) -> Result<bool, PortError> {
    let cards = with.read.cards()?;
    let known = with.known.fix_cards();
    let on_board = |id: &str| cards.iter().find(|c| c.id == id);
    let mut messages = Vec::new();
    let mut created = Vec::new();

    for fix in known.iter().filter(|k| k.is_taken_off) {
        if on_board(&fix.card.id()).is_none() {
            let id = with.write.create_fix_card(&fix.card)?;
            messages.push(format!("put FIX card {id} back"));
            created.push(id);
        }
    }
    if let Some((pulls, runs)) = answer {
        let commits = commits(&runs.runs);
        match to_blame(&commits, runs.is_complete, &cards, &known) {
            Blame::Nobody => {}
            Blame::NotYet => out.messages.push(
                "main is red, but the checks of an earlier commit are still running: no FIX \
                 card yet"
                    .into(),
            ),
            Blame::Commit(commit) => match pulls.iter().find(|p| p.commit == commit.sha) {
                None => out.messages.push(format!(
                    "main is red since commit {}, which belongs to no merged pull request \
                     that GitHub listed: no FIX card",
                    short(commit.sha)
                )),
                Some(pull) if parse_rfc3339(&pull.merged_at) < with.since => {}
                Some(pull) => {
                    let id = with
                        .write
                        .create_fix_card(&card(pull, commit, with.repo)?)?;
                    messages.push(format!("opened FIX card {id}"));
                    created.push(id);
                }
            },
        }
        for fix in recovered(&commits, &known) {
            let id = fix.card.id();
            let is_open = |c: &CardView| c.status != "Done";
            if fix.is_recovery_noted || !on_board(&id).is_some_and(is_open) {
                continue;
            }
            let note =
                format!("{RECOVERED}：main 的 CI 已通過。燈號與狀態不變，請人工確認後結案。");
            match with.write.append_note(&id, &note) {
                Ok(()) => messages.push(format!("noted on {id} that main passes again")),
                Err(e) => out.warnings.push(format!("no note on {id}: {e}")),
            }
        }
    }
    if messages.is_empty() {
        return Ok(true);
    }

    let mut report = with.write.commit();
    out.warnings.append(&mut report.warnings);
    if report.conflict {
        return Ok(false);
    }
    if let Some(e) = report.failure {
        return Err(e);
    }
    for (id, why) in report.rejected {
        if created.contains(&id) {
            return Err(PortError::Rejected(format!("FIX card {id}: {why}")));
        }
        messages.retain(|m| !m.contains(&id));
        out.warnings.push(format!("no note on {id}: {why}"));
    }
    out.messages.append(&mut messages);
    Ok(true)
}

fn short(sha: &str) -> &str {
    sha.get(..8).unwrap_or(sha)
}

struct Commit<'a> {
    sha: &'a str,
    /// When the first of its runs was made, and its number.
    order: (Option<i64>, u64),
    state: MainCi,
    failed_run: Option<u64>,
}

/// The commits of `main`, oldest first.
fn commits(runs: &[MainRun]) -> Vec<Commit<'_>> {
    let mut commits: Vec<Commit> = Vec::new();
    for run in runs {
        if commits.iter().any(|c| c.sha == run.commit) {
            continue;
        }
        let own = || runs.iter().filter(|r| r.commit == run.commit);
        let has = |result| own().any(|r| r.result == result);
        let order = own().map(|r| (parse_rfc3339(&r.created_at), r.id)).min();
        let failed = own().filter(|r| r.result == RunResult::Failed);
        commits.push(Commit {
            sha: &run.commit,
            order: order.unwrap_or_default(),
            state: if has(RunResult::Failed) {
                MainCi::Red
            } else if has(RunResult::Running) {
                MainCi::Running
            } else if has(RunResult::Passed) && !has(RunResult::Unclear) {
                MainCi::Green
            } else {
                MainCi::Unknown
            },
            failed_run: failed.map(|r| r.id).min(),
        });
    }
    commits.sort_by_key(|c| c.order);
    commits
}

fn is_concluded(commit: &Commit) -> bool {
    matches!(commit.state, MainCi::Red | MainCi::Green)
}

enum Blame<'a> {
    Nobody,
    /// An earlier commit may still fail.
    NotYet,
    Commit(&'a Commit<'a>),
}

/// The commit that turned `main` red, unless it had its card already.
fn to_blame<'a>(
    commits: &'a [Commit<'a>],
    is_complete: bool,
    cards: &[CardView],
    known: &[KnownFixCard],
) -> Blame<'a> {
    let last_green = commits.iter().rposition(|c| c.state == MainCi::Green);
    if last_green.is_none() && !is_complete {
        return Blame::Nobody;
    }
    let since = &commits[last_green.map_or(0, |at| at + 1)..];
    let Some(start) = since.iter().position(|c| c.state == MainCi::Red) else {
        return Blame::Nobody;
    };
    let has_card = |c: &Commit| {
        let is_its = |id: &str| {
            let end = fix_card_id(0, c.sha).replacen("FIX-PR0", "", 1);
            id.starts_with("FIX-PR") && id.ends_with(&end)
        };
        known.iter().any(|k| k.card.commit == c.sha) || cards.iter().any(|k| is_its(&k.id))
    };
    if since.iter().any(has_card) {
        return Blame::Nobody;
    }
    if since[..start].iter().any(|c| c.state == MainCi::Running) {
        return Blame::NotYet;
    }
    Blame::Commit(&since[start])
}

/// Known cards whose commit, or one after it, is the latest with a conclusion and passed.
fn recovered<'a>(
    commits: &[Commit],
    known: &'a [KnownFixCard],
) -> impl Iterator<Item = &'a KnownFixCard> {
    let last = commits.iter().rposition(is_concluded);
    let green = last.filter(|at| commits[*at].state == MainCi::Green);
    let is_past = move |fix: &KnownFixCard| {
        // One that is not listed any more is older than all that are.
        let at = commits.iter().position(|c| c.sha == fix.card.commit);
        green.is_some_and(|green| at.map_or(true, |at| at <= green))
    };
    let past: Vec<&KnownFixCard> = known.iter().filter(|k| is_past(k)).collect();
    past.into_iter()
}

/// Links are made of numbers and the configured name: nothing that others wrote is taken.
fn card(pull: &MergedPull, commit: &Commit, repo: &str) -> Result<FixCardSpec, PortError> {
    let web = format!("https://github.com/{repo}");
    let claim = pull.author.iter().map(|author| OwnerClaim {
        branch: pull.branch.clone(),
        owner: author.clone(),
    });
    let verdicts = judge(&SignalSnapshot {
        pull_requests: vec![PullRequestSignal {
            number: pull.number,
            branch: pull.branch.clone(),
            url: format!("{web}/pull/{}", pull.number),
            merged_to_main: true,
            main_ci: commit.state,
            main_ci_run_url: commit
                .failed_run
                .map(|id| format!("{web}/actions/runs/{id}")),
        }],
        owner_claims: claim.collect(),
        ..SignalSnapshot::default()
    });
    let none = || PortError::Rejected("no verdict about the red commit".into());
    let verdict = verdicts.fix_cards.into_iter().next().ok_or_else(none)?;
    Ok(FixCardSpec {
        pr: pull.number,
        commit: commit.sha.into(),
        title: format!("修復 main 的 CI：合併 PR #{} 後轉紅", pull.number),
        owner: match verdict.owner {
            OwnerInference::Known(owner) => owner,
            OwnerInference::Unresolved => String::new(),
        },
        reason: verdict.reason,
        notes: vec![FixNote {
            at: None,
            text: verdict.note,
        }],
        opened_at: None,
    })
}
