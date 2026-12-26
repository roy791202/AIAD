//! The `alert-monitor` program (PD-ALERT-RUNNER-01): one launch, one command, one
//! exit code. It parses the arguments and wires the adapters; it judges nothing.
//!
//! Every file is found from `--root` alone, never from the working directory. The
//! GitHub token is read from [`TOKEN_VAR`] only and handed to the GitHub adapter;
//! no argument, message or file carries it.
use crate::adapters::baseline::{disable, enable, Baseline, Enabled, SinceBaseline};
use crate::adapters::board_restore;
use crate::adapters::boardjson::BoardJsonFile;
use crate::adapters::branch_results::{NoResults, Results, Summary};
use crate::adapters::clock::SystemClock;
use crate::adapters::config::{read_switch, replace_file, ConfigFile, Mode};
use crate::adapters::git_guard::{Git, GuardedWrite, Stop};
use crate::adapters::github::{GhCliGitHub, ProcessGhRunner};
use crate::adapters::github_prs::GhPulls;
use crate::adapters::instance_lock::{InstanceLock, LockError};
use crate::adapters::marks::{HeldState, MarkedBoard, Memory, WriteClock};
use crate::adapters::observe::ObservedBoard;
use crate::adapters::schedule::{self, NoScheduler, TaskScheduler, WindowsTaskScheduler};
use crate::adapters::stale_read;
use crate::adapters::state::StateFile;
use crate::adapters::telegram::{ChannelError, TelegramNotifier};
use crate::adapters::telegram_send::{self, TelegramSend};
use crate::adapters::tick_scheduled::ScheduledTick;
use crate::app::branch_watch::{
    notify, stalled, survey, Notified, Notifying, Sources, GITHUB_DOWN,
};
use crate::app::escalate::{escalate, Escalating, EscalationOutcome};
use crate::app::fix_card::{fix_cards, FixCardOutcome, FixCards};
use crate::app::run_tick::parse_rfc3339;
use crate::ports::{
    BoardReadPort, BoardWritePort, ClockPort, GitHubStatusPort, MainCiPort, MainRuns, MergedPull,
    MonitorStatePort, NotifierPort, PortError, PullPage, PullRequestPort, ThresholdConfigPort,
};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

pub const TOKEN_VAR: &str = "ALERT_MONITOR_GH_TOKEN";

pub(super) const DONE: u8 = 0;
pub(super) const UNUSABLE: u8 = 1;
pub(super) const FAILED: u8 = 2;
const DEGRADED: u8 = 3;
pub(super) const BUSY: u8 = 4;
/// Also of [`Git::check`].
pub(super) const UNFIT: u8 = 5;
const OUT_OF_DATE: u8 = 6;

const NOT_DELIVERED: &str = "a Telegram message could not be delivered";

const HELP: &str = "\
alert-monitor: checks the project board once and ends.

Usage:
  alert-monitor tick    --root <folder> [--scheduled]
  alert-monitor enable  --root <folder>
  alert-monitor disable --root <folder>
  alert-monitor board restore --root <folder> [--dry-run]
  alert-monitor schedule install --root <folder> [--every-minutes <n>] [--dry-run]
  alert-monitor schedule remove [--dry-run]
  alert-monitor schedule status

Commands:
  tick     Run one check. Does nothing while the monitor is off.
  enable   Turn the monitor on and record the time. Only cards updated since
           then are checked. Makes marks.json if there is none.
  disable  Turn the monitor off. The recorded time is kept.
  board restore
           Take the marks of tick off docs/board.json, so that git pull can update
           it. Only you run this; tick and the schedule never do. A backup is
           kept. It refuses if the board has any other change, if it is staged,
           or while a merge or rebase is not finished. Which branch is checked
           out does not matter. Close programs that edit the board first and do
           not use git meanwhile: what happens at the very moment of the change
           is not noticed.
  schedule install
           Let Windows run tick at an interval, as the current user and only
           while signed in. Installing again changes the interval. There is one
           schedule; remove it before installing it for another folder.
           alert-monitor-task.exe must be in the same folder as this program.
  schedule remove
           Remove the schedule. Settings and recorded times are kept.
  schedule status
           Show the schedule and how the last runs went. Changes nothing.

Options:
  --root <folder>      Project folder, as an absolute path. Required, except for
                       schedule remove and schedule status.
  --scheduled          Only for tick: record this run as started by the schedule.
  --every-minutes <n>  Only for schedule install: 5 to 60. Without it, 15.
  --dry-run            Only for board restore, schedule install and schedule
                       remove: show what would be done and change nothing.
  -h, --help           Show this help.

Mode, the setting alert_monitor.mode in config.json:
  \"observe\"  The default. The board is not changed; the cards that would be
             marked are listed in observed.json.
  \"write\"    tick WRITES yellow and red lights, notes and history to
             docs/board.json.

Before each check, tick runs git fetch for main and reads the state of the
project folder. It judges nothing unless main is checked out there without
commits of its own. If the board is not the one of main on GitHub, that one is
judged instead, read only: the board in the folder is not changed. It never
commits, switches branches or updates the folder.

Then it looks at the branches of the Tasks and their pull requests, also while
the board is out of date, and lists in branches.json which stand still. The
board is not changed for that. For it, git fetch keeps a copy of the positions
of the branches on GitHub in refs/alert-monitor/heads/.

WARNING: Do not use it on a real board yet, in either mode. The steps before
that are in docs/product-plan/alert-monitor/09-release-plan.md.

Files, below the project folder:
  docs/board.json                                  the board
  tools/board/runtime/alert-monitor/config.json    settings, written by you
  tools/board/runtime/alert-monitor/baseline.json  the time recorded by enable
  tools/board/runtime/alert-monitor/marks.json     since when cards are red and what
                                                   tick wrote; made by enable; keep it
  tools/board/runtime/alert-monitor/backups/       boards kept by board restore; yours
                                                   to delete
  tools/board/runtime/alert-monitor/state.json     last successful check
  tools/board/runtime/alert-monitor/last-run.json  how the last runs went
  tools/board/runtime/alert-monitor/monitor.lock   held while tick works; may stay
  tools/board/runtime/alert-monitor/observed.json  cards that would be marked
  tools/board/runtime/alert-monitor/main-board.json
  tools/board/runtime/alert-monitor/main-observed.json
                                                   while the board is out of date:
                                                   the board of main, and the cards
                                                   on it that would be marked
  tools/board/runtime/alert-monitor/branches.json  branches that stand still

With alert_monitor.telegram_escalate.enabled in config.json, tick in write mode
also sends one Telegram message for each card that has been red for an hour and
needs a person. In observe mode it sends nothing about cards. In both modes it
sends one for each Task whose branches have stood still for so long that they
have been red for an hour, also while the board is out of date.
If many stand still at once, several messages come in a row, for up to a minute
in each run. If the clock of this computer was ahead for a while, one message may
be left out.

With alert_monitor.show_on_board.enabled in config.json, tick in write mode also
writes to the field \"monitor\" of docs/board.json when the last check succeeded
and whether GitHub could not be read since then. It is off unless you turn it on.
Decide on this before you do:
  - Every check then changes docs/board.json, so git always shows it as changed,
    and git pull refuses once main has a newer board, until board restore.
  - A program that commits the board by itself makes a commit of every check.
    From then on tick ends with exit code 5: main has a commit of its own.
  - The EluSlot app does not show this field yet.
A check that ends with exit code 2 leaves the field as it was. If the field holds
anything else than what the monitor wrote last, for example after an edit, tick
only warns and leaves it alone, and board restore refuses. To let the monitor
write there again, remove the whole field \"monitor\" from docs/board.json; if it
is on main, remove it there. The next completed check writes a new one.
Turned off again, the next completed check in write mode takes the field off. In
observe mode, or with the monitor off, board restore does. A field that somebody
changed has to be removed by hand.

With alert_monitor.fix_cards.enabled in config.json, tick in write mode also opens
a red card FIX-PR<number>-<commit> on docs/board.json when the CI of main fails
after a pull request was merged, one for each time main turns red. It looks at
the last 100 runs of all workflows for pushes to main. Once main passes, the card
gets a note, nothing else: closing it is up to you. A card that you delete is not
opened again. board restore takes the cards off, and the next check in write mode
puts them back. To keep one, commit it with the change that repairs main: a pull
request that changes only the board may not add a card.

Environment:
  ALERT_MONITOR_TELEGRAM_TOKEN, ALERT_MONITOR_TELEGRAM_CHAT_ID
                          The Telegram bot and who gets the messages. Needed only
                          for those messages. They cannot be given as options.
  ALERT_MONITOR_GH_TOKEN  Read-only GitHub token. Needed only when a stale card
                          has a pull request, or a Task that is not Done has a
                          branch, or FIX cards are turned on. It cannot be given
                          as an option.

Exit codes:
  0  done, or the monitor is off
  1  the arguments, the settings, the recorded time or marks.json are not
     usable; or board restore found changes that are not the monitor's
  2  the check failed, for example the board cannot be read or written, or
     observed.json is damaged, or main on GitHub cannot be read, or its board
     is needed and cannot be used, or marks.json
     or branches.json cannot be written; or the schedule could not be read or
     changed; or the board could not be put back
  3  done, but GitHub was needed and could not be read, or the branches could
     not be judged, or a Telegram message could not be delivered; the next
     check tries again
  4  another run is still working on this project; nothing was done
  5  the project folder is not fit: main is not checked out, has a commit that
     is not on GitHub, or a merge or rebase is not finished; the output says
     what to do
  6  the board is out of date: run git pull --ff-only in the project folder;
     the board of main on GitHub was judged instead, read only, and the branches
     were still looked at
";

/// Until the Owner starts the first batch of the release plan (09 §4.1).
const NOT_YET: &str = "WARNING: Do not use it on a real board yet, in either mode. The steps \
     before that are in docs/product-plan/alert-monitor/09-release-plan.md.";

/// What the program needs from the machine it runs on.
pub trait Outside {
    /// Clones share what was read, so one clone can read and another write.
    type Board: BoardReadPort + BoardWritePort + Clone;
    type GitHub: GitHubStatusPort;
    fn clock(&self) -> Rc<dyn ClockPort>;
    /// Value of [`TOKEN_VAR`], if it is set, not empty and usable.
    fn token(&self) -> Option<String>;
    /// [`TOKEN_VAR`] is set, but to something that cannot be a token.
    fn token_unusable(&self) -> bool {
        false
    }
    /// Take the lock of the project folder.
    fn lock(&self, path: &Path) -> Result<InstanceLock, LockError> {
        InstanceLock::acquire(path)
    }
    fn git(&self, root: &Path) -> Git {
        Git::new(root)
    }
    /// The board at `path`; what it writes gets its time from `clock`.
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> Self::Board;
    fn github(&self, repo: &str, token: Option<String>) -> Self::GitHub;
    /// The pull requests of `repo`. Only the real machine has any.
    fn pulls(&self, _repo: &str, _token: Option<String>) -> Box<dyn PullRequestPort> {
        Box::new(NoPulls)
    }
    /// The CI of `main` of `repo`. Only the real machine has any.
    fn main_ci(&self, _repo: &str, _token: Option<String>) -> Box<dyn MainCiPort> {
        Box::new(NoPulls)
    }
    /// Who tells a person. Only the real machine has anybody.
    fn notifier(&self) -> Result<Box<dyn NotifierPort>, PortError> {
        Err(PortError::Unavailable("there is no Telegram here".into()))
    }
    /// The Task Scheduler. Only the real machine has one.
    fn scheduler(&self) -> Box<dyn TaskScheduler> {
        Box::new(NoScheduler)
    }
    /// Path of the running program.
    fn program(&self) -> Option<PathBuf> {
        std::env::current_exe().ok()
    }
}

/// No GitHub to ask.
struct NoPulls;
impl PullRequestPort for NoPulls {
    fn pulls(&self, _: Option<&str>, _: u32, _: Duration) -> Result<PullPage, PortError> {
        Err(PortError::Unavailable("there is no GitHub here".into()))
    }
}

impl MainCiPort for NoPulls {
    fn merged_pulls(&self, _: Duration) -> Result<Vec<MergedPull>, PortError> {
        Err(PortError::Unavailable("there is no GitHub here".into()))
    }
    fn main_runs(&self, _: Duration) -> Result<MainRuns, PortError> {
        Err(PortError::Unavailable("there is no GitHub here".into()))
    }
}

/// Stands in when there is no usable notifier; only something to report makes that a problem.
struct NoNotifier(PortError);
impl NotifierPort for NoNotifier {
    fn escalate(&mut self, _message: &str) -> Result<(), PortError> {
        Err(PortError::Unavailable(message(&self.0).into()))
    }
    /// Which parts are secret is not known here.
    fn redacted(&self, _text: &str) -> String {
        "[not shown]".into()
    }
}

/// Everything that must not be in a message or an error: token and chat, and the part of
/// each that says as much without the rest.
pub fn telegram_secrets(token: &str, chat: &str) -> Vec<String> {
    let secret = token.split_once(':').map_or(token, |(_, secret)| secret);
    let name = chat.trim_start_matches(['@', '-']);
    [token, secret, chat, name].map(String::from).to_vec()
}

/// The real machine.
pub struct System;

impl Outside for System {
    type Board = BoardJsonFile;
    type GitHub = GhCliGitHub;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(SystemClock)
    }
    fn token(&self) -> Option<String> {
        std::env::var(TOKEN_VAR).ok().filter(|t| is_token(t))
    }
    fn token_unusable(&self) -> bool {
        std::env::var_os(TOKEN_VAR).is_some_and(|t| !t.is_empty()) && self.token().is_none()
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> BoardJsonFile {
        BoardJsonFile::new(path, clock)
    }
    fn github(&self, repo: &str, token: Option<String>) -> GhCliGitHub {
        GhCliGitHub::new(ProcessGhRunner, token).with_repo(repo)
    }
    fn pulls(&self, repo: &str, token: Option<String>) -> Box<dyn PullRequestPort> {
        Box::new(GhPulls::new(ProcessGhRunner, token, repo))
    }
    fn main_ci(&self, repo: &str, token: Option<String>) -> Box<dyn MainCiPort> {
        Box::new(self.github(repo, token))
    }
    fn notifier(&self) -> Result<Box<dyn NotifierPort>, PortError> {
        let channel = TelegramSend::from_env().map_err(|e| match e {
            ChannelError::Unavailable(m) | ChannelError::Rejected(m) => PortError::Rejected(m),
        })?;
        let value = |name| std::env::var(name).unwrap_or_default();
        let secrets = telegram_secrets(
            &value(telegram_send::TOKEN_VAR),
            &value(telegram_send::CHAT_VAR),
        );
        Ok(Box::new(TelegramNotifier::new(channel, secrets)))
    }
    fn scheduler(&self) -> Box<dyn TaskScheduler> {
        Box::new(WindowsTaskScheduler::new())
    }
}

/// Visible ASCII only; anything else cannot be sent in a request header.
fn is_token(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic())
}

/// Where everything is, below the project folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub root: PathBuf,
    pub board: PathBuf,
    pub config: PathBuf,
    pub baseline: PathBuf,
    pub marks: PathBuf,
    pub state: PathBuf,
    pub last_run: PathBuf,
    pub lock: PathBuf,
    pub observed: PathBuf,
    pub main_board: PathBuf,
    pub main_observed: PathBuf,
    pub branches: PathBuf,
}

impl Files {
    pub fn under(root: &Path) -> Self {
        let own = root.join("tools/board/runtime/alert-monitor");
        Self {
            root: root.to_path_buf(),
            board: root.join("docs/board.json"),
            config: own.join("config.json"),
            baseline: own.join("baseline.json"),
            marks: own.join("marks.json"),
            state: own.join("state.json"),
            last_run: own.join("last-run.json"),
            lock: own.join("monitor.lock"),
            observed: own.join("observed.json"),
            main_board: own.join("main-board.json"),
            main_observed: own.join("main-observed.json"),
            branches: own.join("branches.json"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Help,
    Tick { scheduled: bool },
    Enable,
    Disable,
}

fn wants_help(args: &[OsString]) -> bool {
    args.iter().any(|a| a == "--help" || a == "-h")
}

/// The command and its project folder. Errors name the option and never repeat
/// what was typed: it could be a token.
fn parse(args: &[OsString]) -> Result<(Command, PathBuf), &'static str> {
    if wants_help(args) {
        return Ok((Command::Help, PathBuf::new()));
    }
    let mut args = args.iter();
    let mut command = match args.next().and_then(|a| a.to_str()) {
        Some("tick") => Command::Tick { scheduled: false },
        Some("enable") => Command::Enable,
        Some("disable") => Command::Disable,
        _ => return Err("the command must be tick, enable, disable, schedule or board restore"),
    };
    let mut root: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match (arg.to_str(), &mut command) {
            (Some("--root"), _) if root.is_some() => return Err("--root is given more than once"),
            (Some("--root"), _) => {
                root = Some(args.next().ok_or("--root needs a folder")?.into());
            }
            (Some("--scheduled"), Command::Tick { scheduled }) => *scheduled = true,
            (Some("--scheduled"), _) => return Err("--scheduled only goes with tick"),
            _ => return Err("only --root <folder> and --scheduled can follow the command"),
        }
    }
    Ok((command, project_folder(root)?))
}

/// The folder given with `--root`, if it can be used.
pub(super) fn project_folder(root: Option<PathBuf>) -> Result<PathBuf, &'static str> {
    let root = root.ok_or("--root <folder> is missing")?;
    if !root.is_absolute() {
        return Err("--root must be an absolute path");
    }
    if !root.is_dir() {
        return Err("--root is not an existing folder");
    }
    Ok(root)
}

pub(super) fn message(e: &PortError) -> &str {
    match e {
        PortError::Unavailable(m) | PortError::Rejected(m) | PortError::Unclassified(m) => m,
    }
}

/// `Rejected` is for the user to put right; anything else may work next time.
pub(super) fn exit_code(e: &PortError) -> u8 {
    match e {
        PortError::Rejected(_) => UNUSABLE,
        _ => FAILED,
    }
}

/// Run one command. `args` is without the program name.
pub fn run<O: Outside>(
    args: &[OsString],
    outside: &O,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    if args.first().is_some_and(|a| a == "schedule") && !wants_help(args) {
        let machine = schedule::Machine {
            scheduler: &*outside.scheduler(),
            clock: &*outside.clock(),
            program: outside.program(),
        };
        return schedule::run(&args[1..], &machine, out, err);
    }
    if args.first().is_some_and(|a| a == "board") && !wants_help(args) {
        return board_restore::run(&args[1..], outside, out, err);
    }
    // Nobody may be reading the output; that changes nothing about the run.
    let (command, root) = match parse(args) {
        Ok(parsed) => parsed,
        Err(why) => {
            let _ = writeln!(err, "alert-monitor: {why}. See alert-monitor --help.");
            return UNUSABLE;
        }
    };
    let files = Files::under(&root);
    let done = match command {
        Command::Help => {
            let _ = write!(out, "{HELP}");
            return DONE;
        }
        Command::Tick { scheduled } => return tick(&files, scheduled, outside, out, err),
        Command::Enable => ConfigFile::load(&files.config).and_then(|config| {
            let done = turn_on(&files, &*outside.clock())?;
            let effect = match config.mode() {
                Mode::Observe => {
                    "Mode observe: tick does not change docs/board.json. Cards that would be \
                     marked are listed in observed.json."
                }
                Mode::Write => "Mode write: tick WRITES lights and notes to docs/board.json.",
            };
            Ok(format!("{done}\n{effect}\n{NOT_YET}"))
        }),
        Command::Disable => disable(&files.config).map(|()| "The monitor is off.".into()),
    };
    match done {
        Ok(text) => {
            let _ = writeln!(out, "{text}");
            DONE
        }
        Err(e) => {
            let _ = writeln!(err, "alert-monitor: {}", message(&e));
            exit_code(&e)
        }
    }
}

/// [`enable`], after making an empty `marks.json` if there is none; an existing one is
/// kept, and an unusable one refused. Refused as well when settings and baseline are one
/// file: writing the baseline would then destroy the settings.
pub fn turn_on(files: &Files, clock: &dyn ClockPort) -> Result<Enabled, PortError> {
    let real = |p: &Path| fs::canonicalize(p).ok();
    if real(&files.config).is_some_and(|c| real(&files.baseline) == Some(c)) {
        return Err(PortError::Rejected(
            "the settings and the baseline must be two different files".into(),
        ));
    }
    // Before the switch opens: without a usable memory nothing would run.
    ConfigFile::load(&files.config)?;
    let is_new = Memory::create(&files.marks)?;
    let done = enable(&files.config, &files.baseline, clock)?;
    Ok(match done {
        Enabled::Unchanged if is_new => Enabled::MemoryStarted,
        done => done,
    })
}

/// What is known about the token; never the token itself.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TokenState {
    Missing,
    Unusable,
    Set,
}

impl TokenState {
    /// Why GitHub could not be read, as far as the token can tell. Always names
    /// [`TOKEN_VAR`].
    fn github_unread(self) -> &'static str {
        match self {
            Self::Missing => "GitHub was needed, but ALERT_MONITOR_GH_TOKEN is not set",
            Self::Unusable => "GitHub was needed, but ALERT_MONITOR_GH_TOKEN is not a usable value",
            Self::Set => {
                "GitHub was needed and could not be read; check the network and \
                 ALERT_MONITOR_GH_TOKEN"
            }
        }
    }
}

/// How one tick went. `reason` is fixed text: no card text and nothing an
/// external service said is kept.
#[derive(Default)]
struct Report {
    /// The commit of `main` on GitHub whose board was judged instead of the local one.
    main: Option<String>,
    code: u8,
    reason: &'static str,
    judged: bool,
    degraded: bool,
    skipped: usize,
    not_written: usize,
    /// Telegram messages that were not delivered.
    not_delivered: usize,
    /// Seconds the Telegram messages about cards took.
    delivery_seconds: i64,
    /// `None` if the branches were not looked at.
    branches: Option<Summary>,
}

fn tick<O: Outside>(
    files: &Files,
    scheduled: bool,
    outside: &O,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    const OFF: &str = "The monitor is off. Nothing was checked.";
    let switch = read_switch(&files.config);
    if switch == Ok(false) {
        let _ = writeln!(out, "{OFF}");
        return DONE;
    }
    // Held until this function returns, after the last run is recorded. Without it
    // nothing is read or written.
    let _lock = match outside.lock(&files.lock) {
        Ok(lock) => lock,
        Err(LockError::Busy) => {
            let _ = writeln!(
                err,
                "alert-monitor: another run is still working on this project. Nothing was done."
            );
            return BUSY;
        }
        Err(LockError::Failed(kind)) => {
            // No folder for the lock means no settings either: say that instead.
            if let (ErrorKind::NotFound, Err(e)) = (kind, &switch) {
                let _ = writeln!(err, "alert-monitor: {}", message(e));
                return exit_code(e);
            }
            let _ = writeln!(
                err,
                "alert-monitor: monitor.lock cannot be opened: {kind:?}. Nothing was done."
            );
            return FAILED;
        }
    };
    // It may have been turned off between the first look and the lock.
    let switch = read_switch(&files.config);
    if switch == Ok(false) {
        let _ = writeln!(out, "{OFF}");
        return DONE;
    }
    let token = outside.token();
    let token_state = if token.is_some() {
        TokenState::Set
    } else if outside.token_unusable() {
        let _ = writeln!(
            err,
            "warning: {TOKEN_VAR} is set, but not a usable value: only visible ASCII \
             characters can be used"
        );
        TokenState::Unusable
    } else {
        TokenState::Missing
    };
    let report = switch
        .and_then(|_| ConfigFile::load(&files.config))
        .map_err(|e| (e, "the settings are not usable"))
        .and_then(|config| {
            let baseline = Baseline::load(&files.baseline, &*outside.clock())
                .map_err(|e| (e, "the baseline is not usable"))?;
            // Before the project folder is checked: what an interrupted run wrote is
            // noted also when this one may not judge. Observing changes nothing here.
            let mut memory =
                Memory::load(&files.marks).map_err(|e| (e, "marks.json is not usable"))?;
            if config.mode() == Mode::Write {
                for problem in memory.remove_leftovers() {
                    let _ = writeln!(err, "warning: {problem}");
                }
                memory
                    .recover(&files.board)
                    .map_err(|e| (e, "an interrupted write could not be finished"))?;
            }
            Ok((config, baseline, memory))
        })
        .and_then(|(config, baseline, memory)| {
            check(
                files,
                &config,
                (baseline, memory),
                (token, token_state),
                outside,
                out,
                err,
            )
            .map_err(|e| (e, "the check could not start"))
        })
        .unwrap_or_else(|(e, reason)| {
            let _ = writeln!(err, "alert-monitor: {}", message(&e));
            Report {
                code: exit_code(&e),
                reason,
                ..Report::default()
            }
        });
    let _ = writeln!(
        out,
        "Exit code {}: {}. Cards skipped: {}, not written: {}.",
        report.code, report.reason, report.skipped, report.not_written
    );
    let run = json!({
        "at": outside.clock().now_rfc3339(),
        "exitCode": report.code,
        "reason": report.reason,
        "judged": match (report.judged, &report.main) {
            (false, _) => "none",
            (true, None) => "local",
            (true, Some(_)) => "main, read only",
        },
        "commit": report.main,
        "degraded": report.degraded,
        "skippedCards": report.skipped,
        "notWrittenCards": report.not_written,
        "notDeliveredMessages": report.not_delivered,
        "branches": report.branches.as_ref().map(|b| json!({
            // As in branches.json, also if that is an earlier result.
            "stalled": b.stalled.map(|(all, _)| all),
            "red": b.stalled.map(|(_, red)| red),
            "undecided": b.undecided,
            "refreshed": b.not_refreshed.is_none(),
        })),
        "tokenSet": token_state != TokenState::Missing,
        "tokenUsable": token_state == TokenState::Set,
    });
    if let Err(e) = record(&files.last_run, scheduled, run) {
        let _ = writeln!(
            err,
            "warning: last-run.json could not be written: {:?}",
            e.kind()
        );
    }
    report.code
}

/// The board first, then the branches. Neither depends on how the other went.
fn check<O: Outside>(
    files: &Files,
    config: &ConfigFile,
    (baseline, memory): (Baseline, Memory),
    (token, token_state): (Option<String>, TokenState),
    outside: &O,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Report, PortError> {
    let git = outside.git(&files.root);
    let start = Start {
        baseline: parse_rfc3339(baseline.enabled_at()),
        at: parse_rfc3339(&outside.clock().now_rfc3339()),
    };
    let mut report = match git.check() {
        Ok(head) => {
            let token = (token.clone(), token_state);
            check_board(
                files,
                config,
                (baseline, memory),
                token,
                (&git, head),
                outside,
                out,
                err,
            )?
        }
        Err(why) => {
            let _ = writeln!(err, "alert-monitor: {}. {}", why.reason, why.advice);
            // Only then is `main` of GitHub known.
            if why.code != OUT_OF_DATE {
                return Ok(Report {
                    code: why.code,
                    reason: why.reason,
                    ..Report::default()
                });
            }
            let token = (token.clone(), token_state);
            let memory = (baseline, memory);
            check_main(files, config, memory, token, (&git, why), outside, out, err)
        }
    };
    if report.code != UNFIT {
        let token = (token, token_state);
        check_branches(
            files,
            config,
            start,
            token,
            &git,
            outside,
            &mut report,
            out,
            err,
        );
    }
    Ok(report)
}

/// Judges the board of `main` on GitHub instead of the one in the folder.
#[allow(clippy::too_many_arguments)]
fn check_main<O: Outside>(
    files: &Files,
    config: &ConfigFile,
    memory: (Baseline, Memory),
    (token, token_state): (Option<String>, TokenState),
    (git, why): (&Git, Stop),
    outside: &O,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Report {
    // Card ids come from the board: no control characters may reach a terminal.
    let mut say = |line: String| {
        let _ = writeln!(err, "{}", line.escape_debug());
    };
    let judged = stale_read::judge_main(files, config, memory, token, git, outside, &mut say);
    let (commit, outcome) = match judged {
        Ok(judged) => (judged.commit, judged.outcome),
        Err(reason) => {
            say(format!("alert-monitor: {reason}. Nothing was judged."));
            return Report {
                code: FAILED,
                reason,
                ..Report::default()
            };
        }
    };
    let _ = writeln!(
        out,
        "Judged the board of main on GitHub instead, read only, at commit {commit}. \
         docs/board.json is not changed. Cards that would be marked are listed in \
         main-observed.json."
    );
    for issue in &outcome.skipped {
        say(format!("skipped {}: {}", issue.card_id, issue.message));
    }
    for issue in &outcome.errors {
        say(format!("not recorded {}: {}", issue.card_id, issue.message));
    }
    if let Some(why) = &outcome.degraded {
        say(format!("degraded: {why}. {}", token_state.github_unread()));
    }
    let (code, reason) = if outcome.errors.is_empty() {
        (why.code, why.reason)
    } else {
        (
            FAILED,
            "some cards of the board of main could not be recorded",
        )
    };
    Report {
        main: Some(commit),
        code,
        reason,
        judged: true,
        degraded: outcome.degraded.is_some(),
        skipped: outcome.skipped.len(),
        not_written: outcome.errors.len(),
        // Nobody is told about cards of a board that is out of date.
        not_delivered: 0,
        delivery_seconds: 0,
        branches: None,
    }
}

/// In epoch seconds: when the monitor was turned on, and when this check began.
struct Start {
    baseline: Option<i64>,
    at: Option<i64>,
}

/// Lists in `branches.json` which branches stand still, notifies a person about them, and
/// adds to `report` how it went.
#[allow(clippy::too_many_arguments)]
fn check_branches<O: Outside>(
    files: &Files,
    config: &ConfigFile,
    start: Start,
    (token, token_state): (Option<String>, TokenState),
    git: &Git,
    outside: &O,
    report: &mut Report,
    out: &mut dyn Write,
    err: &mut dyn Write,
) {
    // Names of branches are among it: no control characters may reach a terminal.
    let mut say = |line: String| {
        let _ = writeln!(err, "{}", line.escape_debug());
    };
    const NOT_SAVED: &str = "branches.json could not be read or written";
    let fail = |report: &mut Report| {
        if [DONE, DEGRADED].contains(&report.code) {
            (report.code, report.reason) = (FAILED, NOT_SAVED);
        }
    };
    let earlier = match Results::load(&files.branches) {
        Ok(earlier) => earlier,
        Err(NoResults::Missing) => Results::default(),
        Err(NoResults::Damaged) => {
            say("warning: branches.json is damaged; it is started over".into());
            Results::default()
        }
        // It may hold a result that must not get lost.
        Err(NoResults::Unreadable(kind)) => {
            say(format!("failed: branches.json cannot be read: {kind:?}"));
            return fail(report);
        }
    };
    let clock = outside.clock();
    let now = clock.now_rfc3339();
    // GitHub was asked for the cards within the same budget.
    let spent = parse_rfc3339(&now).zip(start.at).map(|(now, at)| now - at);
    let spent = spent.map(|s| s - report.delivery_seconds);
    let spent = spent.map_or(0, |s| u64::try_from(s).unwrap_or(0));
    let surveyed = survey(&Sources {
        branches: git,
        pulls: &*outside.pulls(config.repo(), token.clone()),
        ci: &outside.github(config.repo(), token),
        clock: &*clock,
        baseline: start.baseline.unwrap_or(i64::MAX),
        budget_seconds: config.github_budget_seconds().saturating_sub(spent),
        ci_last_seen: &earlier.ci_last_seen(),
    });
    let found = surveyed
        .as_ref()
        .map(|found| (found, stalled(found, config)));
    let mut degraded = None;
    let results = match &found {
        Ok((found, still)) => {
            if !found.undecided.is_empty() {
                degraded = Some("GitHub gave no answer about some branches");
                for u in &found.undecided {
                    let which = u.task.as_ref().unwrap_or(&u.branches[0]);
                    say(format!("not judged {which}: GitHub gave no answer"));
                }
            }
            earlier.refreshed(found, still)
        }
        Err(why) => {
            let (reason, why) = if *why == GITHUB_DOWN {
                let why = token_state.github_unread();
                (why, why)
            } else {
                let reason = "the branches could not be judged; branches.json says why";
                (reason, why.as_str())
            };
            degraded = Some(reason);
            say(format!("degraded: the branches were not judged: {why}"));
            earlier.not_refreshed(&now, why)
        }
    };
    if let Some(reason) = degraded {
        report.degraded = true;
        if report.code == DONE {
            (report.code, report.reason) = (DEGRADED, reason);
        }
    }
    let summary = results.summarize();
    if let Err(e) = results.save(&files.branches) {
        say(format!("failed: {}", message(&e)));
        return fail(report);
    }
    // A reason can name a branch, between quotes; those stay as they are.
    let line = summary.to_string();
    let parts: Vec<String> = line
        .split('"')
        .map(|p| p.escape_debug().to_string())
        .collect();
    let _ = writeln!(out, "Stalled branches: {}", parts.join("\""));
    report.branches = Some(summary);

    // Only `telegram_escalate` decides, not the mode or whether the board is out of date.
    let Ok((found, still)) = &found else {
        return;
    };
    let Some(after_red_minutes) = config.escalate_after_red_minutes() else {
        return;
    };
    let mut notifier = outside
        .notifier()
        .unwrap_or_else(|e| Box::new(NoNotifier(e)));
    // As the check of the board left it.
    let notified = Memory::load(&files.marks).map(|mut memory| {
        notify(Notifying {
            stalled: still,
            now: found.now,
            after_red_minutes,
            memory: &mut memory,
            notifier: &mut *notifier,
            clock: &*clock,
            spent_seconds: report.delivery_seconds,
        })
    });
    let notified = notified.unwrap_or_else(|e| Notified {
        failure: Some(e),
        ..Notified::default()
    });
    for issue in &notified.not_delivered {
        let task = notifier.redacted(&issue.card_id);
        say(format!("not sent {task}: {}", issue.message));
    }
    if !notified.not_delivered.is_empty() {
        report.not_delivered += notified.not_delivered.len();
        report.degraded = true;
        if report.code == DONE {
            (report.code, report.reason) = (DEGRADED, NOT_DELIVERED);
        }
    }
    if let Some(e) = &notified.failure {
        say(format!("failed: {}", message(e)));
        // Also if the board is out of date: the same message will come again.
        if report.code != FAILED {
            (report.code, report.reason) = (FAILED, "marks.json could not be written");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_board<O: Outside>(
    files: &Files,
    config: &ConfigFile,
    (baseline, memory): (Baseline, Memory),
    (token, token_state): (Option<String>, TokenState),
    (git, head): (&Git, String),
    outside: &O,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Report, PortError> {
    let mut state = HeldState::new(StateFile::new(&files.state));
    let began = parse_rfc3339(&outside.clock().now_rfc3339());
    let main_ci = outside.main_ci(config.repo(), token.clone());
    let github = outside.github(config.repo(), token);
    let checked_at = head.clone();
    let mut fixed = FixCardOutcome::default();
    let mut escalated = EscalationOutcome::default();
    let mut tick = |read: &dyn BoardReadPort, write: &mut dyn BoardWritePort| {
        ScheduledTick::new().run(read, write, &*outside.clock(), config, &github, &mut state)
    };
    const NOT_CHECKED: &str = "the board could not be checked";
    let (mut outcome, stopped, failed) = match config.mode() {
        Mode::Observe => {
            let _ = writeln!(
                out,
                "Observing: the board is not changed. Cards that would be marked are listed in \
                 observed.json."
            );
            let board = outside.board(&files.board, outside.clock());
            let observed = ObservedBoard::new(board, &files.observed, outside.clock());
            let mut write = GuardedWrite::new(observed.clone(), git, head);
            let outcome = tick(&SinceBaseline::new(observed, baseline), &mut write)?;
            let failed = if write.write_failed {
                "observed.json could not be read or updated"
            } else {
                NOT_CHECKED
            };
            (outcome, write.stopped, failed)
        }
        Mode::Write => {
            let clock = Rc::new(WriteClock::new(outside.clock()));
            let board = outside.board(&files.board, clock.clone());
            let board = MarkedBoard::new(board, &files.board, clock, memory);
            // The guard comes first: once it stops, `marks.json` is not written either.
            let mut write = GuardedWrite::new(board.clone(), git, head);
            let read = SinceBaseline::new(board.clone(), baseline.clone());
            let mut outcome = tick(&read, &mut write)?;
            if outcome.failure.is_none() {
                let now = outside.clock().now_rfc3339();
                outcome.failure = board.review(&outcome, &baseline, &now).err();
            }
            if outcome.failure.is_none() && config.opens_fix_cards() {
                fixed = fix_cards(FixCards {
                    read: &board,
                    write: &mut write,
                    known: &board,
                    ci: &*main_ci,
                    clock: &*outside.clock(),
                    thresholds: config,
                    repo: config.repo(),
                    since: parse_rfc3339(baseline.enabled_at()),
                    began,
                    is_github_down: outcome.degraded.is_some(),
                });
                outcome.failure = fixed.failure.take();
                outcome.warnings.append(&mut fixed.warnings);
                if fixed.is_degraded && outcome.degraded.is_none() {
                    let now = outside.clock().now_rfc3339();
                    state.record_degraded_tick(&now, GITHUB_DOWN)?;
                }
                for line in &fixed.messages {
                    let _ = writeln!(out, "{}", line.escape_debug());
                }
            }
            // Only once everything about the check itself is saved.
            if let (None, Some(after_red_minutes)) =
                (&outcome.failure, config.escalate_after_red_minutes())
            {
                let mut notifier = outside
                    .notifier()
                    .unwrap_or_else(|e| Box::new(NoNotifier(e)));
                escalated = escalate(Escalating {
                    read: &read,
                    write: &mut write,
                    memory: &mut board.clone(),
                    notifier: &mut *notifier,
                    clock: &*outside.clock(),
                    thresholds: config,
                    github: &github,
                    after_red_minutes,
                    began,
                    is_github_down: outcome.degraded.is_some() || fixed.is_degraded,
                });
                // These are printed.
                let unsent = escalated.not_delivered.iter_mut();
                for issue in unsent.chain(&mut escalated.undecided) {
                    issue.card_id = notifier.redacted(&issue.card_id);
                }
                outcome.failure = escalated.failure.take();
                outcome.errors.append(&mut escalated.not_noted);
            }
            let failed = if board.is_not_saved() {
                "marks.json could not be written"
            } else if write.write_failed {
                "the board could not be written"
            } else {
                NOT_CHECKED
            };
            (outcome, write.stopped, failed)
        }
    };
    if outcome.failure.is_none() {
        let saved = state.save();
        // Not after exit code 2, also if only one card could not be written. Whatever is in
        // the way of this, the check itself is done.
        if config.mode() == Mode::Write && outcome.is_success() {
            let shown = show_state(files, config.shows_on_board(), git, checked_at, outside);
            if let Err(e) = shown {
                outcome.warnings.push(format!(
                    "the state of the monitor on the board was not updated: {}",
                    message(&e)
                ));
            }
        }
        if let Err(e) = saved {
            outcome
                .warnings
                .push(format!("monitor state not saved: {e}"));
        }
    }
    // Card ids come from the board: no control characters may reach a terminal.
    let mut say = |line: String| {
        let _ = writeln!(err, "{}", line.escape_debug());
    };
    for issue in &outcome.skipped {
        say(format!("skipped {}: {}", issue.card_id, issue.message));
    }
    for issue in &outcome.errors {
        say(format!("not written {}: {}", issue.card_id, issue.message));
    }
    for issue in &escalated.undecided {
        say(format!("not decided {}: {}", issue.card_id, issue.message));
    }
    for issue in &escalated.not_delivered {
        say(format!("not sent {}: {}", issue.card_id, issue.message));
    }
    for warning in &outcome.warnings {
        say(format!("warning: {warning}"));
    }
    if let Some(e) = &outcome.failure {
        say(format!("failed: {}", message(e)));
    }
    if let Some(why) = &outcome.degraded {
        say(format!("degraded: {why}. {}", token_state.github_unread()));
    } else if escalated.is_degraded || fixed.is_degraded {
        say(format!("degraded: {}", token_state.github_unread()));
    }
    let is_degraded = outcome.degraded.is_some() || escalated.is_degraded || fixed.is_degraded;
    let (code, reason) = if let Some(why) = stopped {
        say(why.advice.into());
        (why.code, why.reason)
    } else if outcome.failure.is_some() {
        (FAILED, failed)
    } else if !outcome.errors.is_empty() {
        (FAILED, "some cards could not be written or recorded")
    } else if is_degraded {
        (DEGRADED, token_state.github_unread())
    } else if !escalated.not_delivered.is_empty() {
        (DEGRADED, NOT_DELIVERED)
    } else {
        (DONE, "the check was completed")
    };
    Ok(Report {
        main: None,
        code,
        reason,
        judged: outcome.failure.is_none(),
        degraded: is_degraded || !escalated.not_delivered.is_empty(),
        skipped: outcome.skipped.len(),
        not_written: outcome.errors.len(),
        not_delivered: escalated.not_delivered.len(),
        delivery_seconds: escalated.seconds,
        branches: None,
    })
}

/// Copy what `state.json` says about the monitor to the board, or take the copy off if it
/// is not wanted (any more). Noted first, so that `board restore` knows it as the
/// monitor's; what is not known as that stays, as it does there.
fn show_state<O: Outside>(
    files: &Files,
    is_wanted: bool,
    git: &Git,
    head: String,
    outside: &O,
) -> Result<(), PortError> {
    let mut board = BoardJsonFile::new(&files.board, outside.clock());
    board.cards()?;
    let mut memory = Memory::load(&files.marks)?;
    let here = board.monitor();
    let is_own = memory.has_shown(here.as_ref());
    let next =
        match (is_wanted, &here) {
            (true, Some(_)) if !is_own => return Err(PortError::Rejected(
                "the field was not written by it. Remove \"monitor\" from docs/board.json to let \
                 it write there"
                    .into(),
            )),
            (true, _) => Some(StateFile::new(&files.state).to_json()?),
            (false, _) if is_own => None,
            (false, _) => return Ok(()),
        };
    if here == next {
        return Ok(());
    }
    memory.note_shown(here.as_ref(), next.as_ref())?;
    board.set_monitor(next);
    let report = GuardedWrite::new(board, git, head).commit();
    if report.conflict {
        return Err(PortError::Unavailable("it was changed just now".into()));
    }
    report.failure.map_or(Ok(()), Err)
}

/// Keep the latest scheduled and the latest manual run, one of each.
fn record(path: &Path, scheduled: bool, run: Value) -> std::io::Result<()> {
    let old: Value = fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let kept = |slot: &str| old.get(slot).filter(|r| r.is_object()).cloned();
    let runs = if scheduled {
        json!({ "scheduled": run, "manual": kept("manual") })
    } else {
        json!({ "scheduled": kept("scheduled"), "manual": run })
    };
    replace_file(path, &runs.to_string())
}
