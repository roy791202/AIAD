//! The `alert-monitor` program (PD-ALERT-RUNNER-01): one launch, one command, one
//! exit code. It parses the arguments and wires the adapters; it judges nothing.
//!
//! Every file is found from `--root` alone, never from the working directory. The
//! GitHub token is read from [`TOKEN_VAR`] only and handed to the GitHub adapter;
//! no argument, message or file carries it.
use crate::adapters::baseline::{disable, enable, Baseline, Enabled, SinceBaseline};
use crate::adapters::boardjson::BoardJsonFile;
use crate::adapters::clock::SystemClock;
use crate::adapters::config::{read_switch, replace_file, ConfigFile};
use crate::adapters::github::{GhCliGitHub, ProcessGhRunner};
use crate::adapters::state::StateFile;
use crate::adapters::tick_scheduled::ScheduledTick;
use crate::ports::{BoardReadPort, BoardWritePort, ClockPort, GitHubStatusPort, PortError};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub const TOKEN_VAR: &str = "ALERT_MONITOR_GH_TOKEN";

const DONE: u8 = 0;
const UNUSABLE: u8 = 1;
const FAILED: u8 = 2;
const DEGRADED: u8 = 3;

const HELP: &str = "\
alert-monitor: checks the project board once and ends.

Usage:
  alert-monitor tick    --root <folder> [--scheduled]
  alert-monitor enable  --root <folder>
  alert-monitor disable --root <folder>

Commands:
  tick     Run one check. Does nothing while the monitor is off.
  enable   Turn the monitor on and record the time. Only cards updated since
           then are checked.
  disable  Turn the monitor off. The recorded time is kept.

Options:
  --root <folder>  Project folder, as an absolute path. Required.
  --scheduled      Only for tick: record this run as started by the schedule.
  -h, --help       Show this help.

WARNING: this version has no observe-only mode. Once the monitor is on, tick
WRITES yellow and red lights, notes and history to docs/board.json. Do not turn
it on for a real board unless you want that.

Files, below the project folder:
  docs/board.json                                  the board
  tools/board/runtime/alert-monitor/config.json    settings, written by you
  tools/board/runtime/alert-monitor/baseline.json  the time recorded by enable
  tools/board/runtime/alert-monitor/state.json     last successful check
  tools/board/runtime/alert-monitor/last-run.json  how the last runs went

Environment:
  ALERT_MONITOR_GH_TOKEN  Read-only GitHub token. Needed only when a stale card
                          has a pull request. It cannot be given as an option.

Exit codes:
  0  done, or the monitor is off
  1  the arguments, the settings or the recorded time are not usable
  2  the check failed, for example the board cannot be read or written
  3  done, but GitHub was needed and could not be read
";

/// What the program needs from the machine it runs on.
pub trait Outside {
    /// Clones share what was read, so one clone can read and another write.
    type Board: BoardReadPort + BoardWritePort + Clone;
    type GitHub: GitHubStatusPort;
    fn clock(&self) -> Rc<dyn ClockPort>;
    /// Value of [`TOKEN_VAR`], if it is set and not empty.
    fn token(&self) -> Option<String>;
    fn board(&self, path: &Path) -> Self::Board;
    fn github(&self, repo: &str, token: Option<String>) -> Self::GitHub;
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
        std::env::var(TOKEN_VAR).ok().filter(|t| !t.is_empty())
    }
    fn board(&self, path: &Path) -> BoardJsonFile {
        BoardJsonFile::new(path, self.clock())
    }
    fn github(&self, repo: &str, token: Option<String>) -> GhCliGitHub {
        GhCliGitHub::new(ProcessGhRunner, token).with_repo(repo)
    }
}

/// Where everything is, below the project folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub board: PathBuf,
    pub config: PathBuf,
    pub baseline: PathBuf,
    pub state: PathBuf,
    pub last_run: PathBuf,
}

impl Files {
    pub fn under(root: &Path) -> Self {
        let own = root.join("tools/board/runtime/alert-monitor");
        Self {
            board: root.join("docs/board.json"),
            config: own.join("config.json"),
            baseline: own.join("baseline.json"),
            state: own.join("state.json"),
            last_run: own.join("last-run.json"),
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

/// The command and its project folder. Errors name the option and never repeat
/// what was typed: it could be a token.
fn parse(args: &[OsString]) -> Result<(Command, PathBuf), &'static str> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return Ok((Command::Help, PathBuf::new()));
    }
    let mut args = args.iter();
    let mut command = match args.next().and_then(|a| a.to_str()) {
        Some("tick") => Command::Tick { scheduled: false },
        Some("enable") => Command::Enable,
        Some("disable") => Command::Disable,
        _ => return Err("the command must be tick, enable or disable"),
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
    let root = root.ok_or("--root <folder> is missing")?;
    if !root.is_absolute() {
        return Err("--root must be an absolute path");
    }
    if !root.is_dir() {
        return Err("--root is not an existing folder");
    }
    Ok((command, root))
}

fn message(e: &PortError) -> &str {
    match e {
        PortError::Unavailable(m) | PortError::Rejected(m) | PortError::Unclassified(m) => m,
    }
}

/// `Rejected` is for the user to put right; anything else may work next time.
fn exit_code(e: &PortError) -> u8 {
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
        Command::Enable => turn_on(&files, &*outside.clock()).map(|done| {
            format!(
                "{done}\nWARNING: from now on, tick writes lights and notes to docs/board.json. \
                 This version has no observe-only mode."
            )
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

/// [`enable`], refused when settings and baseline are one file: writing the
/// baseline would then destroy the settings.
pub fn turn_on(files: &Files, clock: &dyn ClockPort) -> Result<Enabled, PortError> {
    let real = |p: &Path| fs::canonicalize(p).ok();
    if real(&files.config).is_some_and(|c| real(&files.baseline) == Some(c)) {
        return Err(PortError::Rejected(
            "the settings and the baseline must be two different files".into(),
        ));
    }
    enable(&files.config, &files.baseline, clock)
}

/// How one tick went. `reason` is fixed text: no card text and nothing an
/// external service said is kept.
#[derive(Default)]
struct Report {
    code: u8,
    reason: &'static str,
    judged: bool,
    degraded: bool,
    skipped: usize,
    not_written: usize,
}

fn tick<O: Outside>(
    files: &Files,
    scheduled: bool,
    outside: &O,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let switch = read_switch(&files.config);
    if switch == Ok(false) {
        let _ = writeln!(out, "The monitor is off. Nothing was checked.");
        return DONE;
    }
    let token = outside.token();
    let token_set = token.is_some();
    let report = switch
        .and_then(|_| ConfigFile::load(&files.config))
        .map_err(|e| (e, "the settings are not usable"))
        .and_then(|config| {
            let baseline = Baseline::load(&files.baseline, &*outside.clock())
                .map_err(|e| (e, "the baseline is not usable"))?;
            Ok((config, baseline))
        })
        .and_then(|(config, baseline)| {
            check_board(files, &config, baseline, token, outside, err)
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
        "judged": if report.judged { "local" } else { "none" },
        "degraded": report.degraded,
        "skippedCards": report.skipped,
        "notWrittenCards": report.not_written,
        "tokenSet": token_set,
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

fn check_board<O: Outside>(
    files: &Files,
    config: &ConfigFile,
    baseline: Baseline,
    token: Option<String>,
    outside: &O,
    err: &mut dyn Write,
) -> Result<Report, PortError> {
    let board = outside.board(&files.board);
    let mut write = board.clone();
    let outcome = ScheduledTick::new().run(
        &SinceBaseline::new(board, baseline),
        &mut write,
        &*outside.clock(),
        config,
        &outside.github(config.repo(), token),
        &mut StateFile::new(&files.state),
    )?;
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
    for warning in &outcome.warnings {
        say(format!("warning: {warning}"));
    }
    if let Some(e) = &outcome.failure {
        say(format!("failed: {}", message(e)));
    }
    if let Some(why) = &outcome.degraded {
        say(format!("degraded: {why}"));
    }
    let (code, reason) = if outcome.failure.is_some() {
        (FAILED, "the board could not be checked or written")
    } else if !outcome.errors.is_empty() {
        (FAILED, "some cards could not be written")
    } else if outcome.degraded.is_some() {
        (DEGRADED, "GitHub was needed and could not be read")
    } else {
        (DONE, "the check was completed")
    };
    Ok(Report {
        code,
        reason,
        judged: outcome.failure.is_none(),
        degraded: outcome.degraded.is_some(),
        skipped: outcome.skipped.len(),
        not_written: outcome.errors.len(),
    })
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
