//! When something last happened on a Task that is being worked on, from its branches
//! and pull requests (PD-ALERT-BRANCH-PR-01), and whether that is too long ago
//! (PD-ALERT-BRANCH-STALL-01). A person is notified once about each stall that stays red
//! (PD-ALERT-BRANCH-NOTIFY-01).
//!
//! A wrong "nothing happened" is worse than none, so whatever cannot be told apart is
//! recorded and not judged.
use crate::app::escalate::{clipped, issue, plain, DELIVERY_SECONDS};
use crate::app::run_tick::{parse_rfc3339, CardIssue};
use crate::core::rules::branch_task::{
    drop_unstarted, task_of_branch, Branch, MainTask, PullTitle,
};
use crate::core::rules::stall::{classify_stall, StallClass};
use crate::core::snapshot::{CardStatus, PrCi};
use crate::core::verdict::Light;
use crate::ports::{
    BranchPort, BranchScan, CiState, ClockPort, GitHubStatusPort, NotifierPort, PortError,
    PullRequest, PullRequestPort, PullState, Skipped, ThresholdConfigPort,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::Duration;

/// Where to look, and what is known from before.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub branches: &'a dyn BranchPort,
    pub pulls: &'a dyn PullRequestPort,
    pub ci: &'a dyn GitHubStatusPort,
    pub clock: &'a dyn ClockPort,
    /// When the monitor was switched on, in epoch seconds.
    pub baseline: i64,
    /// What is left of the time for GitHub.
    pub budget_seconds: u64,
    /// By Task, when CI was last seen running.
    pub ci_last_seen: &'a BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Survey {
    /// Epoch seconds at which the survey began.
    pub now: i64,
    /// The Tasks to judge.
    pub active: Vec<TaskActivity>,
    /// Those of them that wait for nothing but a merge: no open pull request is a draft,
    /// and the checks passed for the latest commit there is.
    pub ready: BTreeSet<String>,
    /// Not judged, for good reason.
    pub left_out: Vec<LeftOut>,
    /// Not judged because GitHub did not answer for them. The run is degraded.
    pub undecided: Vec<Undecided>,
    /// Branches that belong to no Task, or to more than one.
    pub unmapped: Vec<String>,
    /// Branches of GitHub that this computer cannot keep.
    pub not_kept: Vec<Skipped>,
    /// Task cards of `main` that lack a field.
    pub unusable_cards: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskActivity {
    pub task: String,
    pub branches: Vec<String>,
    /// None: judge it as work without a pull request.
    pub open_pulls: Vec<OpenPull>,
    pub ci_running: bool,
    /// Epoch seconds, never later than [`Survey::now`].
    pub last_activity: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenPull {
    pub number: u64,
    pub draft: bool,
    pub ci: CiState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub task: String,
    pub branches: Vec<String>,
    pub why: Why,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// The Task is Done on `main`.
    Done,
    /// Its card on `main` lacks a field.
    CardUnusable,
    /// One of its branches cannot be kept on this computer.
    BranchNotKept,
    /// The pull request was merged or closed, and nothing was added since.
    Finished,
    /// The pull request was merged or closed, and its last commit is not on this
    /// computer.
    HeadMissing,
    /// The pull request was merged or closed, and the branch has other commits, not
    /// ones on top of it.
    HeadDiverged,
    /// Another pull request of the Task was merged.
    Merged,
    /// By its status on `main` nobody is developing it.
    NotInDevelopment,
    /// The card itself is judged.
    JudgedOnBoard,
    BeforeBaseline,
    /// A time cannot be read or is later than now.
    TimeUnusable,
}

/// For the Owner; fixed text.
impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Why::Done => "the Task is Done on main",
            Why::CardUnusable => "the card of the Task on main lacks a field",
            Why::BranchNotKept => {
                "a branch of the Task cannot be kept on this computer next to the others"
            }
            Why::Finished => {
                "the pull request was merged or closed and nothing was added to the branch since"
            }
            Why::HeadMissing => {
                "the pull request was merged or closed, and its last commit is not on this \
                 computer, so it cannot be told whether the branch goes on"
            }
            Why::HeadDiverged => {
                "the pull request was merged or closed, and the branch was rebased or amended, \
                 so it cannot be told whether it goes on"
            }
            Why::Merged => {
                "a pull request was merged from a branch that has the id of the Task in its name; \
                 its card is judged from then on"
            }
            Why::NotInDevelopment => "by its status on main nobody is developing the Task",
            Why::JudgedOnBoard => "the card itself is judged",
            Why::BeforeBaseline => "nothing happened since the monitor was turned on",
            Why::TimeUnusable => "a time cannot be read or is later than now",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undecided {
    /// `None` if the name of the branch points to no Task: a title could.
    pub task: Option<String>,
    pub branches: Vec<String>,
}

const DONE: &str = "Done";

/// Longest one question may take, within what is left of the budget.
const QUERY_SECONDS: u64 = 30;
/// This many failures in a row mean that GitHub as a whole is away.
const FAILURE_LIMIT: u32 = 3;

// Fixed text: nothing that GitHub said is repeated.
pub const GITHUB_DOWN: &str = "GitHub unavailable";
const BUDGET_SPENT: &str = "GitHub query time budget used up";
const NO_CLOCK: &str = "the time of this computer could not be read";

/// A Task on which nothing happened for too long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stalled<'a> {
    pub work: &'a TaskActivity,
    pub idle_minutes: u64,
    pub light: Light,
    /// Whole minutes since it became red; 0 as long as it is not.
    pub red_minutes: u64,
    /// As in [`Survey::ready`].
    pub is_ready: bool,
}

/// Without an open pull request a Task is judged as In Progress, with one as In Review.
pub fn stalled<'a>(found: &'a Survey, limits: &dyn ThresholdConfigPort) -> Vec<Stalled<'a>> {
    let judge = |work: &'a TaskActivity| {
        let status = if work.open_pulls.is_empty() {
            CardStatus::InProgress
        } else {
            CardStatus::InReview
        };
        let ci = if work.ci_running {
            PrCi::Running
        } else {
            PrCi::NoProgress
        };
        let idle = found.now.saturating_sub(work.last_activity) / 60;
        let idle_minutes = u64::try_from(idle).unwrap_or(0);
        let limits = limits.thresholds(status);
        let light = match classify_stall(idle_minutes, limits, ci) {
            StallClass::Quiet | StallClass::Hold => return None,
            StallClass::YellowSlow | StallClass::YellowStalling => Light::Yellow,
            StallClass::RedStuck => Light::Red,
        };
        Some(Stalled {
            work,
            idle_minutes,
            light,
            red_minutes: idle_minutes.saturating_sub(limits.severe_minutes),
            is_ready: found.ready.contains(&work.task),
        })
    };
    found.active.iter().filter_map(judge).collect()
}

/// Remembers for good which stalls a person was notified about.
pub trait StallMemory {
    /// Whether that was done for a stall of the Task that began at `last_activity` or
    /// later, up to `now`. Later ones count because the time goes back when the branch that
    /// was active last is deleted, and that is no new stall.
    fn is_reported(&self, task: &str, last_activity: i64, now: i64) -> bool;
    /// Whether [`Self::record_reported`] can work now.
    fn check_recording(&mut self) -> Result<(), PortError>;
    /// An `Err` means it is not remembered.
    fn record_reported(
        &mut self,
        task: &str,
        last_activity: i64,
        at: &str,
    ) -> Result<(), PortError>;
}

/// What [`notify`] works with.
pub struct Notifying<'a> {
    pub stalled: &'a [Stalled<'a>],
    /// [`Survey::now`]
    pub now: i64,
    /// Minutes a stall has to be red first.
    pub after_red_minutes: u64,
    pub memory: &'a mut dyn StallMemory,
    pub notifier: &'a mut dyn NotifierPort,
    pub clock: &'a dyn ClockPort,
    /// What earlier messages of this run took of the time for all of them.
    pub spent_seconds: i64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Notified {
    /// By Task. Tried again by the next check.
    pub not_delivered: Vec<CardIssue>,
    /// A delivery cannot be remembered.
    pub failure: Option<PortError>,
}

/// One message for each stall that has been red for long enough. Each is remembered before
/// the next one is sent, as for the cards (`escalate`).
pub fn notify(with: Notifying<'_>) -> Notified {
    let mut out = Notified::default();
    let due = |s: &&Stalled<'_>| {
        s.light == Light::Red
            && s.red_minutes >= with.after_red_minutes
            && !with
                .memory
                .is_reported(&s.work.task, s.work.last_activity, with.now)
    };
    let due: Vec<&Stalled<'_>> = with.stalled.iter().filter(due).collect();
    if due.is_empty() {
        return out;
    }
    // Otherwise the same messages would be sent again and again.
    if let Err(e) = with.memory.check_recording() {
        out.failure = Some(e);
        return out;
    }
    let time = || parse_rfc3339(&with.clock.now_rfc3339());
    let began = time();
    for stall in due {
        let task = &stall.work.task;
        let taken = time().zip(began).map_or(0, |(now, began)| now - began);
        if with.spent_seconds.saturating_add(taken.max(0)) >= DELIVERY_SECONDS {
            let why = "no time left; the next check goes on";
            out.not_delivered.push(issue(task, why));
            continue;
        }
        if let Err(e) = with.notifier.escalate(&message(stall)) {
            out.not_delivered.push(issue(task, e.to_string()));
            // Anything else would most likely stop the next one as well.
            if matches!(e, PortError::Rejected(_)) {
                continue;
            }
            break;
        }
        let at = with.clock.now_rfc3339();
        let last_activity = stall.work.last_activity;
        if let Err(e) = with.memory.record_reported(task, last_activity, &at) {
            out.failure = Some(e);
            break;
        }
    }
    out
}

/// Names and numbers only: no title of a pull request or card.
fn message(stall: &Stalled<'_>) -> String {
    let work = stall.work;
    let quoted = |text: &String| format!("「{}」", plain(text));
    let branches: Vec<String> = work.branches.iter().map(quoted).collect();
    let pulls: Vec<String> = work
        .open_pulls
        .iter()
        .map(|p| p.number.to_string())
        .collect();
    let pulls = if pulls.is_empty() {
        "沒有".into()
    } else {
        pulls.join("、")
    };
    // Each part is cut on its own, so that together they fit and the ending stays.
    format!(
        "【EluSlot 監控】工單的分支停住了\n\
         工單：{}\n\
         分支：{}\n\
         PR：{}\n\
         沒有活動：{} 分鐘\n\
         {}",
        clipped(&quoted(&work.task), 400),
        clipped(&branches.join("、"), 3000),
        clipped(&pulls, 400),
        stall.idle_minutes,
        if stall.is_ready {
            "CI 綠，等你合併"
        } else {
            "沒有動靜"
        },
    )
}

/// Why a question has no answer.
enum Unread {
    /// Only this question.
    One,
    /// Nothing more can be asked, and nothing concluded.
    All(&'static str),
}

/// With the time of its last update.
type Pull = (PullRequest, i64);

/// Asks GitHub within the budget.
struct Asker<'a> {
    from: &'a Sources<'a>,
    started: i64,
    failures: u32,
}

impl Asker<'_> {
    fn limit(&self) -> Result<Duration, Unread> {
        let now = parse_rfc3339(&self.from.clock.now_rfc3339()).unwrap_or(i64::MAX);
        // A clock that was set back gives no more time than there was.
        let spent = u64::try_from(now.saturating_sub(self.started)).unwrap_or(0);
        match self.from.budget_seconds.saturating_sub(spent) {
            0 => Err(Unread::All(BUDGET_SPENT)),
            left => Ok(Duration::from_secs(left.min(QUERY_SECONDS))),
        }
    }

    fn ask<T>(
        &mut self,
        question: impl FnOnce(Duration) -> Result<T, PortError>,
    ) -> Result<T, Unread> {
        let limit = self.limit()?;
        if let Ok(answer) = question(limit) {
            self.failures = 0;
            return Ok(answer);
        }
        self.failures += 1;
        Err(if self.failures < FAILURE_LIMIT {
            Unread::One
        } else {
            Unread::All(GITHUB_DOWN)
        })
    }

    /// The pull requests of `branch`, or all that were updated since the baseline.
    /// Never only a part of them.
    fn pulls(&mut self, branch: Option<&str>) -> Result<Vec<Pull>, Unread> {
        let mut found = Vec::new();
        for page in 1.. {
            let answer = self.ask(|limit| self.from.pulls.pulls(branch, page, limit))?;
            let mut is_last = answer.is_last;
            for pull in answer.pulls {
                let at = parse_rfc3339(&pull.updated_at).ok_or(Unread::One)?;
                is_last |= branch.is_none() && at < self.from.baseline;
                // One that is updated meanwhile moves the others to the next page.
                let known = |(p, _): &Pull| p.number == pull.number;
                if !found.iter().any(known) {
                    found.push((pull, at));
                }
            }
            if is_last {
                break;
            }
        }
        // A fork may have a branch of the same name.
        found.retain(|(p, _)| p.head_repo.as_ref() == Some(&p.base_repo));
        Ok(found)
    }
}

/// How a branch stands to its pull requests.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// An open one, or none at all.
    Live,
    /// Commits were added after the last one was merged or closed.
    GoesOn,
    Over(Why),
}

fn standing(branch: &Branch, pulls: &[Pull], git: &dyn BranchPort) -> Result<Standing, PortError> {
    let own = || {
        pulls
            .iter()
            .map(|(p, _)| p)
            .filter(|p| p.branch == branch.name)
    };
    if own().next().is_none() || own().any(|p| p.state == PullState::Open) {
        return Ok(Standing::Live);
    }
    for pull in own() {
        if branch.tip == pull.head_sha || git.contains(&pull.head_sha, &branch.tip)? == Some(true) {
            return Ok(Standing::Over(Why::Finished));
        }
    }
    let last = own().max_by_key(|p| p.number);
    let contains = last.map(|p| git.contains(&branch.tip, &p.head_sha));
    Ok(match contains.transpose()?.flatten() {
        Some(true) => Standing::GoesOn,
        Some(false) => Standing::Over(Why::HeadDiverged),
        None => Standing::Over(Why::HeadMissing),
    })
}

fn reason(e: PortError) -> String {
    match e {
        PortError::Unavailable(m) | PortError::Rejected(m) | PortError::Unclassified(m) => m,
    }
}

/// An `Err` says why nothing can be concluded about any branch.
pub fn survey(from: &Sources<'_>) -> Result<Survey, String> {
    let time = || parse_rfc3339(&from.clock.now_rfc3339()).ok_or(NO_CLOCK);
    let now = time()?;
    let scan = from.branches.scan().map_err(reason)?;
    let mut asker = Asker {
        from,
        started: time()?,
        failures: 0,
    };
    let (pulls, unanswered) = read_pulls(&mut asker, &scan)?;
    let facts = Facts {
        ids: scan
            .tasks
            .iter()
            .map(|t| t.id.as_str())
            .chain(scan.unusable_cards.iter().map(String::as_str))
            .collect(),
        scan: &scan,
        pulls: &pulls,
        unanswered: &unanswered,
        now,
    };
    let mut branches = scan.branches.clone();
    for branch in &mut branches {
        branch.task = facts.task_of(&branch.name).map(String::from);
    }
    drop_unstarted(&mut branches, |task| {
        pulls
            .iter()
            .any(|(p, _)| facts.task_of(&p.branch) == Some(task))
    });

    let mut found = Survey {
        now,
        not_kept: scan.skipped.clone(),
        unusable_cards: scan.unusable_cards.clone(),
        ..Survey::default()
    };
    for branch in branches.iter().filter(|b| b.task.is_none()) {
        if unanswered.contains(&branch.name) {
            found.undecided.push(Undecided {
                task: None,
                branches: vec![branch.name.clone()],
            });
        } else {
            found.unmapped.push(branch.name.clone());
        }
    }
    let of_pulls = pulls.iter().filter(|(p, _)| p.state == PullState::Open);
    let of_pulls = of_pulls.filter_map(|(p, _)| facts.task_of(&p.branch));
    let tasks: BTreeSet<&str> = branches
        .iter()
        .filter_map(|b| b.task.as_deref())
        .chain(of_pulls)
        .collect();
    for task in tasks {
        let own = branches.iter().filter(|b| b.task.as_deref() == Some(task));
        judge_task(
            &facts,
            &mut asker,
            task,
            &own.collect::<Vec<_>>(),
            &mut found,
        )?;
    }
    Ok(found)
}

/// The pull requests that matter, and the branches for which GitHub gave no answer.
fn read_pulls(
    asker: &mut Asker<'_>,
    scan: &BranchScan,
) -> Result<(Vec<Pull>, BTreeSet<String>), String> {
    let mut unanswered = BTreeSet::new();
    // Nothing GitHub knows could change what is Done.
    let is_open = |b: &&Branch| {
        let is_done = |t: &MainTask| t.status == DONE && b.task.as_ref() == Some(&t.id);
        !scan.tasks.iter().any(is_done)
    };
    if !scan.branches.iter().any(|b| is_open(&b)) {
        return Ok((Vec::new(), unanswered));
    }
    // Without the list nothing is known about any of them.
    let mut pulls = asker.pulls(None).map_err(|why| match why {
        Unread::One => GITHUB_DOWN,
        Unread::All(why) => why,
    })?;
    // A pull request that is not in the list has not moved since the baseline. It
    // matters only if its branch, another one of the Task or its checks have.
    let (baseline, ci_last_seen) = (asker.from.baseline, asker.from.ci_last_seen);
    let matters = |b: &Branch| {
        let related = |o: &&Branch| o.name == b.name || o.task.is_some() && o.task == b.task;
        let mut related = scan.branches.iter().filter(related);
        let seen = b.task.as_ref().and_then(|t| ci_last_seen.get(t));
        related.any(|o| !o.at.is_some_and(|at| at < baseline))
            || seen.is_some_and(|at| *at >= baseline)
    };
    for branch in scan.branches.iter().filter(is_open).filter(|b| matters(b)) {
        // Of the older ones the list may have only some.
        let is_listed = |(p, at): &Pull| p.branch == branch.name && *at >= baseline;
        if pulls.iter().any(is_listed) {
            continue;
        }
        match asker.pulls(Some(&branch.name)) {
            Ok(more) => {
                pulls.retain(|(p, _)| p.branch != branch.name);
                pulls.extend(more);
            }
            Err(Unread::One) => {
                unanswered.insert(branch.name.clone());
            }
            Err(Unread::All(why)) => return Err(why.into()),
        }
    }
    Ok((pulls, unanswered))
}

struct Facts<'a> {
    scan: &'a BranchScan,
    pulls: &'a [Pull],
    unanswered: &'a BTreeSet<String>,
    /// Those of damaged cards too: a branch of one belongs to no other Task.
    ids: Vec<&'a str>,
    now: i64,
}

impl<'a> Facts<'a> {
    /// By the name of a branch or the titles of its open pull requests.
    fn task_of(&self, branch: &str) -> Option<&'a str> {
        let own = self.pulls.iter().filter(|(p, _)| p.branch == branch);
        let titles = own.map(|(p, _)| PullTitle {
            title: &p.title,
            open: p.state == PullState::Open,
        });
        task_of_branch(branch, &titles.collect::<Vec<_>>(), &self.ids)
    }
}

/// Whether the checks of `pull` are those of the latest commit on its Task, whose
/// `branches` are given. `false` also if that cannot be told: somebody would merge without
/// the rest.
fn is_latest(
    asker: &Asker<'_>,
    pull: &PullRequest,
    branches: &[&Branch],
    has_pull: impl Fn(&str) -> bool,
) -> bool {
    let git = asker.from.branches;
    let Some(own) = branches.iter().find(|b| b.name == pull.branch) else {
        return false;
    };
    let is_newer = |b: &&&Branch| b.at > own.at || b.at == own.at && b.tip != own.tip;
    if branches.iter().filter(is_newer).any(|b| !has_pull(&b.name)) {
        return false;
    }
    let is_time_left = || asker.limit().is_ok();
    let has_all_of = |tip: &str| {
        tip == pull.head_sha
            || is_time_left() && matches!(git.contains(&pull.head_sha, tip), Ok(Some(true)))
    };
    // Of two that went apart the scan has only the newer one.
    let has_local = || match git.local_tip(&pull.branch) {
        Ok(tip) => tip.map_or(true, |tip| has_all_of(&tip)),
        Err(_) => false,
    };
    has_all_of(&own.tip) && is_time_left() && has_local()
}

/// Adds `task` with its `branches` to the list of `found` where it belongs.
fn judge_task(
    facts: &Facts<'_>,
    asker: &mut Asker<'_>,
    task: &str,
    branches: &[&Branch],
    found: &mut Survey,
) -> Result<(), String> {
    let from = asker.from;
    let of_task = |p: &PullRequest| facts.task_of(&p.branch) == Some(task);
    let pulls: Vec<&Pull> = facts.pulls.iter().filter(|(p, _)| of_task(p)).collect();
    let open = || pulls.iter().filter(|(p, _)| p.state == PullState::Open);
    let mut names: Vec<String> = branches.iter().map(|b| b.name.clone()).collect();
    for (pull, _) in open() {
        if !names.contains(&pull.branch) {
            names.push(pull.branch.clone());
        }
    }
    let left_out = |branches: Vec<String>, why: Why| LeftOut {
        task: task.into(),
        branches,
        why,
    };
    let undecided = |branches: Vec<String>| Undecided {
        task: Some(task.into()),
        branches,
    };

    let Some(card) = facts.scan.tasks.iter().find(|t| t.id == task) else {
        found.left_out.push(left_out(names, Why::CardUnusable));
        return Ok(());
    };
    if card.status == DONE {
        found.left_out.push(left_out(names, Why::Done));
        return Ok(());
    }
    let mut not_kept = facts.scan.skipped.iter();
    if not_kept.any(|s| facts.task_of(&s.name) == Some(task)) {
        found.left_out.push(left_out(names, Why::BranchNotKept));
        return Ok(());
    }
    if names.iter().any(|n| facts.unanswered.contains(n)) {
        found.undecided.push(undecided(names));
        return Ok(());
    }

    let (mut live, mut goes_on) = (open().next().is_some(), false);
    let mut over: BTreeMap<Why, Vec<String>> = BTreeMap::new();
    for branch in branches {
        match standing(branch, facts.pulls, from.branches).map_err(reason)? {
            Standing::Live => live = true,
            Standing::GoesOn => (live, goes_on) = (true, true),
            Standing::Over(why) => over.entry(why).or_default().push(branch.name.clone()),
        }
    }
    if live {
        // One that is finished is nothing special while others go on.
        over.remove(&Why::Finished);
    }
    let over = over.into_iter().map(|(why, names)| left_out(names, why));
    found.left_out.extend(over);
    if !live {
        return Ok(());
    }

    if !goes_on {
        let merged = pulls.iter().any(|(p, _)| p.state == PullState::Merged);
        let why = match card.status.as_str() {
            _ if merged && open().next().is_none() => Some(Why::Merged),
            "Backlog" | "Todo" => None,
            "In Progress" => match parse_rfc3339(&card.updated_at) {
                None => Some(Why::TimeUnusable),
                Some(at) if at >= from.baseline => Some(Why::JudgedOnBoard),
                Some(_) => None,
            },
            _ => Some(Why::NotInDevelopment),
        };
        if let Some(why) = why {
            found.left_out.push(left_out(names, why));
            return Ok(());
        }
    }

    // All of them count: a branch that is not judged may still show work.
    let times = branches
        .iter()
        .map(|b| b.at)
        .chain(open().map(|(_, at)| Some(*at)));
    let times: Option<Vec<i64>> = times.map(|at| at.filter(|at| *at <= facts.now)).collect();
    let Some(mut last_activity) = times.and_then(|t| t.into_iter().max()) else {
        found.left_out.push(left_out(names, Why::TimeUnusable));
        return Ok(());
    };
    if let Some(seen) = from.ci_last_seen.get(task).filter(|at| **at <= facts.now) {
        last_activity = last_activity.max(*seen);
    }
    if last_activity < from.baseline {
        found.left_out.push(left_out(names, Why::BeforeBaseline));
        return Ok(());
    }

    let mut open_pulls = Vec::new();
    for (pull, _) in open() {
        match asker.ask(|limit| from.ci.pr_status_within(pull.number, limit)) {
            Ok(status) => open_pulls.push(OpenPull {
                number: pull.number,
                draft: pull.draft,
                ci: if status.checks_running {
                    CiState::Running
                } else {
                    status.ci
                },
            }),
            Err(Unread::One) => {
                found.undecided.push(undecided(names));
                return Ok(());
            }
            Err(Unread::All(why)) => return Err(why.into()),
        }
    }
    // With several of them, only if all are: which one is meant could not be told.
    let is_green = |p: &OpenPull| !p.draft && p.ci == CiState::Green;
    let has_pull = |name: &str| open().any(|(p, _)| p.branch == name);
    if !open_pulls.is_empty()
        && open_pulls.iter().all(is_green)
        && open().all(|(p, _)| is_latest(asker, p, branches, has_pull))
    {
        found.ready.insert(task.into());
    }
    let ci_running = open_pulls.iter().any(|p| p.ci == CiState::Running);
    found.active.push(TaskActivity {
        task: task.into(),
        branches: names,
        open_pulls,
        ci_running,
        last_activity: if ci_running { facts.now } else { last_activity },
    });
    Ok(())
}
