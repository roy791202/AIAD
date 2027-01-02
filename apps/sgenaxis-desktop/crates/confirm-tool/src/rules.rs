//! The rules for a confirmation, one after the other: 09-open-decisions.md, section 2, "what
//! the verifier has to do before writing a confirmation". The numbers are the steps there.
use crate::asked::Asked;
use crate::credential::Credential;
use crate::folders::{is_within, Folders};
use crate::loaded::Loaded;
use crate::platform::{Job, Platform, Pull, Run, Tree};
use crate::references::{direct, Direct, Paths};
use crate::text::{folded, is_commit, is_plain_path, WORKFLOWS};
use eluslot_authority::adapters::github::status::{RequiredCheck, RequiredStatus};
use eluslot_authority::adapters::seam::{CommandRunner, SecretSource};
use eluslot_authority_runner::policy_file::MergePolicy;
use eluslot_authority_runner::trusted_file::TrustedFile;
use std::collections::{BTreeMap, BTreeSet};

/// The engine compares everything in there with the same workflows (`main` of 09, section 2).
const MAIN: &str = "main";
/// What is checked, rather than what checks; the independent acceptance looks at it.
const CHECKED: &str = "apps/";
/// As long as a description on the platform may be.
const LONGEST: usize = 140;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// Shown to hold.
    Holds,
    /// Cannot be told.
    Unclear,
    /// Shown not to hold.
    DoesNotHold,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// `None`: for every gate.
    pub gate: Option<&'static str>,
    pub rule: &'static str,
    pub state: State,
    /// What it is about, for a person. Nothing foreign but names of files of `main`.
    pub about: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gate {
    pub name: &'static str,
    /// Number and attempt of each run that it goes by.
    pub runs: BTreeMap<u64, u64>,
    /// The name of the status that would be written.
    pub context: Option<String>,
    /// What would be written into it.
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub head: String,
    pub target: String,
    pub gates: Vec<Gate>,
    pub items: Vec<Item>,
}

impl Found {
    /// The worst of all that counts for this gate.
    pub fn state_of(&self, gate: &str) -> State {
        let items = self.items.iter();
        let items = items.filter(|item| item.gate.is_none() || item.gate == Some(gate));
        let worst = items.map(|item| item.state).max();
        worst.unwrap_or(State::Unclear)
    }
}

/// What is found goes here.
#[derive(Default)]
struct Items(Vec<Item>);

impl Items {
    fn add(&mut self, gate: Option<&'static str>, rule: &'static str, state: State) {
        self.about(gate, rule, state, Vec::new());
    }

    fn about(
        &mut self,
        gate: Option<&'static str>,
        rule: &'static str,
        state: State,
        about: Vec<String>,
    ) {
        self.0.push(Item {
            gate,
            rule,
            state,
            about,
        });
    }
}

fn state(holds: Option<bool>) -> State {
    match holds {
        Some(true) => State::Holds,
        Some(false) => State::DoesNotHold,
        None => State::Unclear,
    }
}

/// An error if there is nothing to go through: nothing is known then.
pub fn check(
    runner: &dyn CommandRunner,
    credential: &Credential,
    folders: &Folders,
    asked: &Asked,
    built_of: &str,
) -> Result<Found, &'static str> {
    let policy = TrustedFile::new(runner, credential).read();
    let policy = policy.map_err(|_| "the policy file cannot be read")?;
    let policy = MergePolicy::parse(&policy).map_err(|_| "the policy file is not valid")?;
    let repository = policy.repository(&asked.repository);
    let sources = &repository
        .ok_or("the policy file does not list the repository")?
        .evidence_sources;
    let secret = credential.secret();
    let platform = Platform {
        runner,
        secret: secret.map_err(|_| "there is no credential")?,
        repository: &asked.repository,
    };
    let number = asked.number;
    let pull = platform.pull(number);
    let pull = pull.ok_or("the pull request cannot be read")?;
    let mut items = Items::default();
    items.add(
        None,
        "the tool was built of a known commit",
        state(is_commit(built_of).then_some(true)),
    );
    items.add(
        None,
        "1: the pull request is open",
        state(Some(pull.is_open)),
    );

    let events = platform.events(number);
    items.add(
        None,
        "2: the target branch of the pull request was never changed",
        state(events.as_deref().map(is_target_kept)),
    );
    let is_rewritten = platform.is_rewritten(&pull.base);
    items.add(
        None,
        "3: the history of the target branch was never rewritten",
        state(is_rewritten.map(|is_rewritten| !is_rewritten)),
    );

    let runs = platform.runs(&pull.head);
    let required = [
        ("ci", &sources.ci, &sources.ci_confirmation),
        (
            "security",
            &sources.security,
            &sources.security_confirmation,
        ),
    ];
    let mut gates = Vec::new();
    for (name, checks, confirmation) in required {
        let gate = Checker {
            platform: &platform,
            pull: &pull,
            number,
            runs: runs.as_deref(),
            items: &mut items,
        };
        gates.push(gate.gate(name, checks, confirmation.as_ref()));
    }

    let workflows = sources.ci.iter().chain(&sources.security);
    let workflows: BTreeSet<&str> = workflows.map(|check| &*check.workflow).collect();
    let heads = Heads::read(&platform, &pull);
    sources_are_the_same(
        &platform,
        folders.of(&asked.repository),
        &workflows,
        number,
        &pull,
        heads.as_ref(),
        &mut items,
    );

    // Everything that can change while the rest is read. What could not be read the first
    // time has its own line above.
    let is_same = || {
        let is_same = platform.pull(number)? == pull
            && platform.events(number) == events
            && platform.is_rewritten(&pull.base) == is_rewritten
            && platform.runs(&pull.head) == runs
            && Heads::read(&platform, &pull) == heads;
        // Changed is not wrong, but has to be looked at again.
        is_same.then_some(true)
    };
    items.add(
        None,
        "5: nothing changed while it was read",
        state(is_same()),
    );
    Ok(Found {
        head: pull.head,
        target: pull.base,
        gates,
        items: items.0,
    })
}

/// Of the target branch, and of `main`.
#[derive(PartialEq, Eq)]
struct Heads {
    target: String,
    main: String,
}

impl Heads {
    fn read(platform: &Platform<'_>, pull: &Pull) -> Option<Self> {
        let target = platform.head_of(&pull.base)?;
        let main = if pull.base == MAIN {
            target.clone()
        } else {
            platform.head_of(MAIN)?
        };
        Some(Self { target, main })
    }
}

/// Every event that has to do with the target counts, whether somebody did it or the
/// platform, and whether it came to anything or not.
fn is_target_kept(events: &[String]) -> bool {
    !events.iter().any(|event| {
        event.contains("base_ref") || event.contains("base_change") || event.contains("retarget")
    })
}

struct Checker<'c> {
    platform: &'c Platform<'c>,
    pull: &'c Pull,
    number: u64,
    runs: Option<&'c [Run]>,
    items: &'c mut Items,
}

impl Checker<'_> {
    fn gate(
        self,
        name: &'static str,
        checks: &[RequiredCheck],
        confirmation: Option<&RequiredStatus>,
    ) -> Gate {
        let gate = Some(name);
        let has_sources = !checks.is_empty() && confirmation.is_some();
        self.items.add(
            gate,
            "the policy file names the checks and the confirmation",
            state(has_sources.then_some(true)),
        );
        let (mut used, mut ended) = (BTreeMap::new(), State::Holds);
        let (mut is_ours, mut about) = (State::Holds, Vec::new());
        for check in checks {
            let all = self.runs.unwrap_or_default().iter();
            let of_it: Vec<&Run> = all.filter(|run| run.workflow == check.workflow).collect();
            let Some(run) = Run::latest(&of_it) else {
                (ended, is_ours) = (ended.max(State::Unclear), is_ours.max(State::Unclear));
                continue;
            };
            // An earlier one that still goes on can yet come to something else.
            let is_settled = of_it.iter().all(|run| run.is_completed);
            let job = self.platform.job(run, &self.pull.head, &check.job);
            ended = ended.max(match job {
                Some(Job::Succeeded) if is_settled => State::Holds,
                Some(Job::NotSucceeded) => State::DoesNotHold,
                _ => State::Unclear,
            });
            if used.insert(run.id, run.attempt).is_none() {
                let pulls = self.platform.pulls_from(run);
                let is_this = pulls.and_then(|pulls| match pulls[..] {
                    // It has to be there itself.
                    [] => None,
                    [only] => Some(only == self.number),
                    _ => Some(false),
                });
                if is_this != Some(true) {
                    about.push(format!("run {}", run.id));
                }
                is_ours = is_ours.max(state(is_this));
            }
        }
        if checks.is_empty() {
            (ended, is_ours) = (State::Unclear, State::Unclear);
        }
        let rule = "2: each run is of this head, and of a branch with no other pull request";
        self.items.about(gate, rule, is_ours, about);
        self.items.add(
            gate,
            "4: every required check has ended with success",
            ended,
        );
        let text = self.text(&used);
        let fits = (!used.is_empty()).then_some(text.len() <= LONGEST);
        self.items.add(
            gate,
            "what would be written is not too long",
            state(fits.filter(|fits| *fits)),
        );
        Gate {
            name,
            text: (fits == Some(true)).then_some(text),
            runs: used,
            context: confirmation.map(|status| status.context.clone()),
        }
    }

    /// The one way to write it. The engine compares it as a whole.
    fn text(&self, runs: &BTreeMap<u64, u64>) -> String {
        let runs: Vec<String> = runs.iter().map(|(id, n)| format!("{id}.{n}")).collect();
        let (number, base) = (self.number, &self.pull.base);
        format!("v1 pr={number} base={base} runs={}", runs.join(","))
    }
}

const IN_THE_LIST: &str = "3: the workflows refer only to files in the approved folders";
const NOT_TOUCHED: &str = "3: the pull request changes nothing in these folders";
const AS_MAIN: &str = "3: these folders are the same in the head, the target branch and main";
const SINCE: &str = "3: no commit on the target branch touched them since the head left it";
const LOADED: &str = "3: what lies in the root, where programs look by themselves, is that of main";

/// The workflows, and whatever they refer to.
fn sources_are_the_same(
    platform: &Platform<'_>,
    folders: Option<&[String]>,
    workflows: &BTreeSet<&str>,
    number: u64,
    pull: &Pull,
    heads: Option<&Heads>,
    items: &mut Items,
) {
    let (Some(folders), Some(heads)) = (folders, heads) else {
        let about = match folders {
            None => vec!["the list of folders does not have this repository".to_owned()],
            Some(_) => Vec::new(),
        };
        for rule in [IN_THE_LIST, NOT_TOUCHED, AS_MAIN, SINCE, LOADED] {
            items.about(None, rule, State::Unclear, about.clone());
        }
        return;
    };
    let mut kept: Vec<&str> = vec![WORKFLOWS];
    kept.extend(folders.iter().map(String::as_str));
    let main = platform.tree(&heads.main);

    let (is_listed, about) = match &main {
        Some(tree) => are_listed(platform, tree, heads, workflows, folders),
        None => (State::Unclear, Vec::new()),
    };
    items.about(None, IN_THE_LIST, is_listed, about);

    let is_kept = |paths: &[String]| !paths.iter().any(|path| is_within(path, &kept));
    let changed = platform.changed_files(number, pull);
    items.add(None, NOT_TOUCHED, state(changed.as_deref().map(is_kept)));

    // The head and the target branch, without `main` itself.
    let others = BTreeSet::from([&pull.head, &heads.target]);
    let others = others.into_iter().filter(|commit| **commit != heads.main);
    let others: Option<Vec<Tree>> = others.map(|commit| platform.tree(commit)).collect();
    let is_as_main = || {
        let of_main = content(main.as_ref()?, &kept)?;
        let others = others.as_ref()?.iter();
        let others = others.map(|tree| content(tree, &kept));
        let others: Vec<_> = others.collect::<Option<_>>()?;
        Some(others.iter().all(|other| *other == of_main))
    };
    items.add(None, AS_MAIN, state(is_as_main()));

    let since = || {
        let left_at = platform.merge_base(&heads.target, &pull.head)?;
        let commits = platform.commits_between(&left_at, &heads.target)?;
        let files = commits.iter().map(|commit| platform.files_of(commit));
        Some(files.collect::<Option<Vec<_>>>()?.concat())
    };
    let since = since();
    items.add(None, SINCE, state(since.as_deref().map(is_kept)));

    let differing = || {
        let main = main.as_ref()?;
        let loaded = Loaded::of(main, &kept);
        let of_main = loaded.all_of(main);
        let touched = changed.iter().chain(&since).flatten();
        let touched = touched.filter(|path| loaded.has(path)).cloned();
        let mut all: BTreeSet<String> = touched.collect();
        for tree in others.as_ref()? {
            let other = loaded.all_of(tree);
            let paths = of_main.keys().chain(other.keys());
            all.extend(paths.filter(|p| of_main.get(*p) != other.get(*p)).cloned());
        }
        (changed.is_some() && since.is_some()).then_some(all)
    };
    // What such a file does to the checks cannot be told, so it is not said to be wrong.
    let differing = differing();
    let is_same = differing.as_ref().is_some_and(BTreeSet::is_empty);
    let about = differing.iter().flatten();
    let about = about.map(|path| format!("{} is new or changed", told(path)));
    items.about(
        None,
        LOADED,
        state(is_same.then_some(true)),
        about.collect(),
    );
}

/// All files in these folders. `None` if one of the folders is not there, or if a link or a
/// submodule is: what that leads to is somewhere else.
fn content(tree: &Tree, folders: &[&str]) -> Option<BTreeMap<String, (String, String)>> {
    if !folders.iter().all(|folder| tree.folders.contains(*folder)) {
        return None;
    }
    let files = tree.files.iter();
    let files = files.filter(|(path, _)| is_within(path, folders));
    let files: BTreeMap<_, _> = files.map(|(p, c)| (p.clone(), c.clone())).collect();
    let is_file = |mode: &str| matches!(mode, "100644" | "100755");
    files
        .values()
        .all(|(mode, _)| is_file(mode))
        .then_some(files)
}

/// Whether the workflows refer only to what is in the folders, and where they do not. Those
/// that they run are looked at as well.
fn are_listed(
    platform: &Platform<'_>,
    main: &Tree,
    heads: &Heads,
    workflows: &BTreeSet<&str>,
    folders: &[String],
) -> (State, Vec<String>) {
    let paths = Paths::new(main.files.keys().map(String::as_str));
    let mut open: Vec<String> = workflows.iter().map(|file| (*file).to_owned()).collect();
    let (mut seen, mut worst, mut about) = (BTreeSet::new(), State::Holds, Vec::new());
    while let Some(file) = open.pop() {
        if !seen.insert(file.clone()) {
            continue;
        }
        let text = platform.workflow(&file, &heads.main);
        let Some(Direct {
            paths,
            workflows,
            unclear,
        }) = text.map(|text| direct(&text, &paths))
        else {
            worst = worst.max(State::Unclear);
            about.push(format!("{file} cannot be read"));
            continue;
        };
        open.extend(workflows);
        for line in unclear {
            worst = worst.max(State::Unclear);
            about.push(format!(
                "{file} line {line}: it is not clear what this refers to"
            ));
        }
        for (line, path) in paths {
            let is_checked = path.starts_with(CHECKED) || folded(&path) == "apps";
            if is_checked || is_within(&path, folders) || is_within(&path, &[WORKFLOWS]) {
                continue;
            }
            worst = State::DoesNotHold;
            about.push(format!(
                "{file} line {line}: {} is outside the list",
                told(&path)
            ));
        }
    }
    about.sort();
    (worst, about)
}

/// A name of a file, unless it has signs that could be taken for something else.
fn told(path: &str) -> &str {
    match path {
        "" => "the repository as a whole",
        path if is_plain_path(path) => path,
        _ => "a file",
    }
}
