//! The Windows schedule (PD-ALERT-SCHEDULE-01): install, remove and show the one
//! task that runs the monitor.
//!
//! The Task Scheduler is asked through a fixed PowerShell script and the COM object
//! `Schedule.Service`. Values travel through stdin and are never part of a command.
//! Only error codes are looked at, because texts follow the language of Windows.
use crate::adapters::baseline::Baseline;
use crate::adapters::branch_results::{NoResults, Results};
use crate::adapters::config::{read_switch, ConfigFile};
use crate::adapters::process_tree::{self, ProcessTree};
use crate::adapters::runner::{message, project_folder, Files, DONE, FAILED, TOKEN_VAR, UNUSABLE};
use crate::adapters::state::StateFile;
use crate::ports::{ClockPort, MonitorStatePort, PortError, ThresholdConfigPort};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fmt::{self, Write as _};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// The one task this program creates, replaces or deletes.
pub const TASK: &str = r"\EluSlot\AlertMonitor";
/// The program without a console window, expected next to this one.
pub const PROGRAM: &str = "alert-monitor-task.exe";

const DEFAULT_MINUTES: u64 = 15;
/// A run may take this much longer than its GitHub budget.
const EXTRA_SECONDS: u64 = 5 * 60;

// ---- the Task Scheduler, as the commands see it ----

/// A task as Windows has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The XML definition.
    pub definition: String,
    /// Exit code of the last run, or a Task Scheduler status.
    pub last_result: u32,
    /// Whether Windows may start it. The user can turn that off.
    pub enabled: bool,
}

/// Why the Task Scheduler did not do what was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    NotFound,
    Denied,
    /// Any other error code.
    Failed(u32),
    /// No usable answer: what happened is not known.
    NoAnswer(&'static str),
}

impl Problem {
    pub fn from_code(code: u32) -> Self {
        match code {
            0x8007_0002 | 0x8007_0003 => Self::NotFound,
            0x8007_0005 => Self::Denied,
            other => Self::Failed(other),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "the task was not found"),
            Self::Denied => write!(f, "Windows denied access to the task (0x80070005)"),
            Self::Failed(code) => write!(f, "the Task Scheduler failed (0x{code:08X})"),
            Self::NoAnswer(why) => write!(f, "no answer from the Task Scheduler: {why}"),
        }
    }
}

/// What is needed from the Windows Task Scheduler. `task` is a full path like [`TASK`].
pub trait TaskScheduler {
    fn find(&self, task: &str) -> Result<Found, Problem>;
    /// Create the task, or replace the existing one if `replace`.
    fn register(&self, task: &str, definition: &str, replace: bool) -> Result<(), Problem>;
    fn delete(&self, task: &str) -> Result<(), Problem>;
}

/// Stands in where no Task Scheduler was provided.
pub struct NoScheduler;

impl NoScheduler {
    const NONE: Problem = Problem::NoAnswer("there is no Task Scheduler here");
}

impl TaskScheduler for NoScheduler {
    fn find(&self, _: &str) -> Result<Found, Problem> {
        Err(Self::NONE)
    }
    fn register(&self, _: &str, _: &str, _: bool) -> Result<(), Problem> {
        Err(Self::NONE)
    }
    fn delete(&self, _: &str) -> Result<(), Problem> {
        Err(Self::NONE)
    }
}

// ---- commands ----

/// What the schedule commands need from the machine.
pub struct Machine<'a> {
    pub scheduler: &'a dyn TaskScheduler,
    pub clock: &'a dyn ClockPort,
    /// Path of the running program.
    pub program: Option<PathBuf>,
}

enum Action {
    Install {
        root: PathBuf,
        minutes: u64,
        dry_run: bool,
    },
    Remove {
        dry_run: bool,
    },
    Status,
}

/// Errors name the option and never repeat what was typed: it could be a token.
fn parse(args: &[OsString]) -> Result<Action, &'static str> {
    let mut args = args.iter();
    let command = args.next().and_then(|a| a.to_str());
    let (mut root, mut minutes, mut dry_run) = (None::<PathBuf>, None, false);
    let others = match command {
        Some("install") => {
            "only --root <folder>, --every-minutes <number> and --dry-run can follow \
             schedule install"
        }
        Some("remove") => "only --dry-run can follow schedule remove",
        Some("status") => "nothing can follow schedule status",
        _ => return Err("schedule needs install, remove or status"),
    };
    while let Some(arg) = args.next() {
        match (command, arg.to_str()) {
            (Some("install"), Some("--root")) if root.is_some() => {
                return Err("--root is given more than once")
            }
            (Some("install"), Some("--root")) => {
                root = Some(args.next().ok_or("--root needs a folder")?.into());
            }
            (Some("install"), Some("--every-minutes")) if minutes.is_some() => {
                return Err("--every-minutes is given more than once")
            }
            (Some("install"), Some("--every-minutes")) => {
                let number = args
                    .next()
                    .and_then(|n| n.to_str())
                    .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|n| n.parse().ok())
                    .filter(|n| (5..=60).contains(n));
                minutes = Some(number.ok_or("--every-minutes needs a whole number from 5 to 60")?);
            }
            (Some("install" | "remove"), Some("--dry-run")) => dry_run = true,
            _ => return Err(others),
        }
    }
    Ok(match command {
        Some("install") => Action::Install {
            root: project_folder(root)?,
            minutes: minutes.unwrap_or(DEFAULT_MINUTES),
            dry_run,
        },
        Some("remove") => Action::Remove { dry_run },
        _ => Action::Status,
    })
}

/// Exit code and what to say about it.
type Failure = (u8, String);

fn unusable(why: impl Into<String>) -> Failure {
    (UNUSABLE, why.into())
}

fn failed(what: &str, why: Problem) -> Failure {
    let hint = match why {
        Problem::NoAnswer(_) => " It may still have happened: check with schedule status.",
        _ => "",
    };
    (FAILED, format!("{what}: {why}.{hint}"))
}

/// Run `schedule <args>`; `args` is without the word `schedule`.
pub fn run(args: &[OsString], machine: &Machine, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let done = match parse(args) {
        Err(why) => Err(unusable(format!("{why}. See alert-monitor --help."))),
        Ok(Action::Install {
            root,
            minutes,
            dry_run,
        }) => install(root, minutes, dry_run, machine),
        Ok(Action::Remove { dry_run }) => remove(dry_run, machine.scheduler),
        Ok(Action::Status) => status(machine),
    };
    match done {
        Ok(text) => {
            let _ = writeln!(out, "{}", text.trim_end());
            DONE
        }
        Err((code, why)) => {
            let _ = writeln!(err, "alert-monitor: {why}");
            code
        }
    }
}

/// The installed task, if there is one.
fn look_up(scheduler: &dyn TaskScheduler) -> Result<Option<Found>, Failure> {
    match scheduler.find(TASK) {
        Ok(found) => Ok(Some(found)),
        Err(Problem::NotFound) => Ok(None),
        Err(why) => Err((
            FAILED,
            format!("the schedule could not be looked up: {why}."),
        )),
    }
}

fn limit_seconds(config: &ConfigFile) -> Option<u64> {
    config.github_budget_seconds().checked_add(EXTRA_SECONDS)
}

/// The Task Scheduler replaces `$(Arg0)` to `$(Arg32)` in the arguments when it starts a
/// task. The path of the program and the arguments may contain environment variables, so
/// `%NAME%` is replaced as well. No way to write them literally is documented, so the
/// run could get another folder than the one shown.
/// <https://learn.microsoft.com/en-us/windows/win32/taskschd/task-actions>
/// <https://learn.microsoft.com/en-us/windows/win32/api/taskschd/nn-taskschd-iexecaction>
fn refuse_variables(which: &str, path: &Path) -> Result<(), Failure> {
    let text = path.to_string_lossy();
    if text.contains("$(") || text.contains('%') {
        return Err(unusable(format!(
            "the path of the {which} folder contains $( or %. Windows may replace such parts \
             when it starts the task, and the run would then use another path. Nothing was \
             changed. Rename or move the folder, then install again."
        )));
    }
    Ok(())
}

/// Longest `Command` of a task (`pathType` of the schema).
/// <https://learn.microsoft.com/en-us/windows/win32/taskschd/task-scheduler-schema>
const MAX_PROGRAM: usize = 260;

fn refuse_long_program(program: &Path) -> Result<(), Failure> {
    let length = program.to_string_lossy().encode_utf16().count();
    if length > MAX_PROGRAM {
        return Err(unusable(format!(
            "the path of the program, {PROGRAM}, has {length} characters. Windows allows \
             {MAX_PROGRAM} in a schedule. Nothing was changed. Move the program folder to a \
             shorter path, then install again."
        )));
    }
    Ok(())
}

/// Whether the user has turned the task off, as a whole or only its trigger.
fn is_disabled(found: &Found) -> bool {
    let trigger = found
        .definition
        .split_once("<TimeTrigger")
        .and_then(|(_, rest)| rest.split_once("</TimeTrigger>"))
        .and_then(|(trigger, _)| element(trigger, "Enabled"));
    !found.enabled || trigger.is_some_and(|t| matches!(t.trim(), "false" | "0"))
}

fn install(
    root: PathBuf,
    minutes: u64,
    dry_run: bool,
    machine: &Machine,
) -> Result<String, Failure> {
    let config = ConfigFile::load(&Files::under(&root).config)
        .map_err(|e| unusable(message(&e).to_string()))?;
    let limit_seconds = limit_seconds(&config)
        .ok_or_else(|| unusable("config: github_tick_budget_seconds is too large"))?;
    let program = machine
        .program
        .as_ref()
        .map(|p| p.with_file_name(PROGRAM))
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            unusable(format!(
                "{PROGRAM} was not found. It must be in the same folder as this program."
            ))
        })?;
    refuse_variables("project", &root)?;
    refuse_variables("program", &program)?;
    refuse_long_program(&program)?;
    let found = look_up(machine.scheduler)?;
    let disabled = found.as_ref().is_some_and(is_disabled);
    if let Some(found) = &found {
        let Some(installed) = Task::read(&found.definition) else {
            return Err(unusable(format!(
                "{TASK} is there, but its definition cannot be read. Nothing was changed. Run \
                 schedule remove first."
            )));
        };
        if !same_folder(&installed.root, &root) {
            return Err(unusable(format!(
                "the schedule is installed for another project folder, {}. Nothing was changed. \
                 Run schedule remove first.",
                installed.root.display()
            )));
        }
    }
    let task = Task {
        root,
        minutes,
        limit_seconds,
    };
    let definition = task
        .definition(&program, &machine.clock.now_rfc3339())
        .map_err(unusable)?;
    if dry_run {
        let change = if found.is_some() { "replace" } else { "create" };
        let enable = if disabled {
            "\nThe schedule is disabled in Windows; installing would enable it again."
        } else {
            ""
        };
        return Ok(format!(
            "Dry run: nothing was changed. This would {change} the task {TASK} for the current \
             user:\n{definition}{enable}"
        ));
    }
    machine
        .scheduler
        .register(TASK, &definition, found.is_some())
        .map_err(|why| failed("the schedule could not be installed", why))?;
    Ok(format!(
        "The schedule is installed: {TASK} runs every {minutes} minutes for {}.\nWhile the \
         monitor is off, each run ends at once.{}",
        task.root.display(),
        if disabled {
            "\nNOTE: The schedule was disabled in Windows; it is enabled again."
        } else {
            ""
        }
    ))
}

fn remove(dry_run: bool, scheduler: &dyn TaskScheduler) -> Result<String, Failure> {
    const NOTHING: &str = "The schedule is not installed; there was nothing to remove.";
    if dry_run {
        return Ok(match look_up(scheduler)? {
            Some(_) => format!("Dry run: nothing was changed. This would remove the task {TASK}."),
            None => NOTHING.into(),
        });
    }
    match scheduler.delete(TASK) {
        Ok(()) => Ok(format!("The schedule was removed: {TASK}.")),
        Err(Problem::NotFound) => Ok(NOTHING.into()),
        Err(why) => Err(failed("the schedule could not be removed", why)),
    }
}

/// Reads only. The token is judged by what the last scheduled run recorded, never by
/// the environment of this process, which may differ.
fn status(machine: &Machine) -> Result<String, Failure> {
    let Some(found) = look_up(machine.scheduler)? else {
        return Ok(format!("Schedule: not installed ({TASK})"));
    };
    let result = match found.last_result {
        0x41301 => "0x41301, running now".into(),
        0x41302 => "0x41302, the task is disabled".into(),
        0x41303 => "0x41303, has not run yet".into(),
        0x41306 => "0x41306, the last run was ended before it was done".into(),
        code => format!("0x{code:X}"),
    };
    let disabled = is_disabled(&found);
    let Some(task) = Task::read(&found.definition) else {
        return Ok(format!(
            "Schedule: {TASK} is there, but its definition cannot be read. Run schedule remove, \
             then schedule install.{}\nLast result: {result}",
            if disabled {
                " It is disabled in Windows."
            } else {
                ""
            }
        ));
    };
    let files = Files::under(&task.root);
    let config = ConfigFile::load(&files.config);
    let why = |e: PortError| message(&e).to_string();
    let switch = match read_switch(&files.config) {
        Ok(true) => "on".into(),
        Ok(false) => "off".into(),
        Err(e) => why(e),
    };
    let baseline = match Baseline::load(&files.baseline, machine.clock) {
        Ok(b) => format!("usable, {}", b.enabled_at()),
        Err(e) => why(e),
    };
    let state = StateFile::new(&files.state);
    let last_success = match state.last_success_tick() {
        Ok(at) => at.unwrap_or_else(|| "none yet".into()),
        Err(e) => why(e),
    };
    let degraded = match state.degraded() {
        Ok(Some((at, reason))) => format!("{at}, {reason}"),
        Ok(None) => "no".into(),
        Err(e) => why(e),
    };
    let branches = match Results::load(&files.branches) {
        Ok(results) => results.summarize().to_string(),
        Err(NoResults::Missing) => "not looked at yet".into(),
        Err(NoResults::Damaged) => "branches.json is damaged".into(),
        Err(NoResults::Unreadable(_)) => "branches.json cannot be read".into(),
    };
    let runs = last_runs(&files.last_run);
    let run = |slot: &str| match &runs {
        Ok(runs) => describe_run(&runs[slot]),
        Err(why) => (*why).into(),
    };
    let scheduled = runs.as_ref().map_or(&Value::Null, |r| &r["scheduled"]);
    let token = match (&scheduled["tokenSet"], &scheduled["tokenUsable"]) {
        (Value::Bool(false), _) => "not set",
        (Value::Bool(true), Value::Bool(false)) => "set, but not a usable value",
        (Value::Bool(true), _) => "set",
        _ => "unknown",
    };
    let mut text = String::new();
    for (name, value) in [
        (
            "Schedule",
            if disabled {
                format!(
                    "installed, but disabled in Windows, so it does not run ({TASK}). Enable it \
                     in the Task Scheduler, or run schedule install again."
                )
            } else {
                format!("installed ({TASK})")
            },
        ),
        ("Project folder", task.root.display().to_string()),
        ("Interval", format!("every {} minutes", task.minutes)),
        ("Time limit", format!("{} seconds", task.limit_seconds)),
        ("Last result", result),
        ("Switch", switch),
        (
            "Settings",
            config
                .as_ref()
                .map_or_else(|e| message(e).into(), |_| "usable".into()),
        ),
        ("Baseline", baseline),
        ("Last scheduled run", run("scheduled")),
        ("Last manual run", run("manual")),
        ("Last successful check", last_success),
        ("Degraded", degraded),
        ("Stalled branches", branches),
        ("GitHub token in the last scheduled run", token.into()),
    ] {
        // Files can hold anything; no control character may reach a terminal.
        let value: String = value
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let _ = writeln!(text, "{name}: {value}");
    }
    if config.is_ok_and(|c| limit_seconds(&c).map_or(true, |s| s > task.limit_seconds)) {
        text.push_str(
            "NOTE: github_tick_budget_seconds was raised, but the schedule still has the old \
             time limit. Run schedule install again.\n",
        );
    }
    Ok(text)
}

/// `last-run.json`; a file that does not exist holds no runs.
fn last_runs(path: &Path) -> Result<Value, &'static str> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|_| "last-run.json is not valid JSON"),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Value::Null),
        Err(_) => Err("last-run.json cannot be read"),
    }
}

fn describe_run(run: &Value) -> String {
    let (Some(at), Some(code), Some(reason)) = (
        run["at"].as_str(),
        run["exitCode"].as_u64(),
        run["reason"].as_str(),
    ) else {
        return "none recorded".into();
    };
    let judged = run["judged"].as_str().unwrap_or("unknown");
    format!("{at}, exit code {code}: {reason} (board judged: {judged})")
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

// ---- the task definition ----

/// What the task says about a run of the monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Task {
    root: PathBuf,
    minutes: u64,
    limit_seconds: u64,
}

const BEFORE_ROOT: &str = "tick --root \"";
const AFTER_ROOT: &str = "\" --scheduled";

impl Task {
    /// The XML definition: current user, no raised rights, no stored password, one
    /// run at a time, a missed run is made up for, also on battery power. The order of the
    /// elements in `TimeTrigger` is that of the schema (`triggerBaseType`, a sequence):
    /// <https://learn.microsoft.com/en-us/windows/win32/taskschd/task-scheduler-schema>
    fn definition(&self, program: &Path, start: &str) -> Result<String, &'static str> {
        let text = |path: &Path| {
            path.to_str()
                .filter(|p| {
                    !p.chars()
                        .any(|c| c.is_control() || "\"\u{fffe}\u{ffff}".contains(c))
                })
                .map(String::from)
                .ok_or("a path has characters that a Windows task cannot hold")
        };
        let root = text(&self.root)?;
        // Backslashes before the closing quote would otherwise escape it.
        let ending = &root[root.trim_end_matches('\\').len()..];
        let arguments = format!("{BEFORE_ROOT}{root}{ending}{AFTER_ROOT}");
        Ok(format!(
            r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <TimeTrigger>
      <StartBoundary>{start}</StartBoundary>
      <Repetition>
        <Interval>PT{minutes}M</Interval>
      </Repetition>
    </TimeTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT{limit}S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
            minutes = self.minutes,
            start = escape(start),
            limit = self.limit_seconds,
            command = escape(&text(program)?),
            arguments = escape(&arguments),
        ))
    }

    /// Read back a definition written by [`Self::definition`], also after Windows
    /// has added its own elements. `None` for anything else.
    fn read(xml: &str) -> Option<Self> {
        let arguments = element(xml, "Arguments")?;
        let quoted = arguments
            .strip_prefix(BEFORE_ROOT)?
            .strip_suffix(AFTER_ROOT)?;
        let bare = quoted.trim_end_matches('\\');
        let slashes = quoted.len() - bare.len();
        if bare.contains('"') || slashes % 2 != 0 {
            return None;
        }
        Some(Self {
            root: quoted[..bare.len() + slashes / 2].into(),
            minutes: duration_seconds(&element(xml, "Interval")?)? / 60,
            limit_seconds: duration_seconds(&element(xml, "ExecutionTimeLimit")?)?,
        })
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Text of the element, which must be there exactly once and hold only text.
fn element(xml: &str, name: &str) -> Option<String> {
    let (_, rest) = xml.split_once(&format!("<{name}>"))?;
    let (inner, rest) = rest.split_once(&format!("</{name}>"))?;
    if inner.contains('<') || rest.contains(&format!("<{name}")) {
        return None;
    }
    let mut parts = inner.split('&');
    let mut text = parts.next()?.to_string();
    for part in parts {
        let (entity, after) = part.split_once(';')?;
        text.push(match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = entity.strip_prefix('#')?;
                char::from_u32(match number.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                })?
            }
        });
        text.push_str(after);
    }
    Some(text)
}

/// Seconds of an XML duration such as `PT15M` or `P1DT2H`, without months or years.
fn duration_seconds(text: &str) -> Option<u64> {
    let text = text.strip_prefix('P')?;
    let (days, time) = match text.split_once('T') {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (text, ""),
    };
    if days.is_empty() && time.is_empty() {
        return None;
    }
    let mut total: u64 = 0;
    for (mut rest, units) in [
        (days, &[('D', 86_400)][..]),
        (time, &[('H', 3600), ('M', 60), ('S', 1)]),
    ] {
        for (unit, seconds) in units {
            if let Some((number, after)) = rest.split_once(*unit) {
                if !number.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let part = number.parse::<u64>().ok()?.checked_mul(*seconds)?;
                total = total.checked_add(part)?;
                rest = after;
            }
        }
        if !rest.is_empty() {
            return None;
        }
    }
    Some(total)
}

// ---- the real Task Scheduler ----

/// Reads one JSON request from stdin and prints one JSON answer, both plain ASCII.
/// `at` tells whether the error concerns the task or came before it was looked for.
/// Flags of `RegisterTask`: 2 creates, 4 replaces; logon type 3 is the token of the
/// signed-in user, so there is no user name and no password. It must stay free of
/// double quotes.
const SCRIPT: &str = r"
$ErrorActionPreference = 'Stop'
function Get-Code($problem) { $problem.Exception.GetBaseException().HResult }
$at = 'start'
try {
    $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $service = New-Object -ComObject Schedule.Service
    $service.Connect()
    $answer = @{ code = 0 }
    if ($request.do -ceq 'find') {
        $at = 'task'
        $task = $service.GetFolder('\' + $request.folder).GetTask($request.name)
        $at = 'read'
        $answer.definition = [string]$task.Xml
        $answer.lastResult = [long]$task.LastTaskResult
        $answer.enabled = [bool]$task.Enabled
    } elseif ($request.do -ceq 'delete') {
        $at = 'task'
        $service.GetFolder('\' + $request.folder).DeleteTask($request.name, 0)
    } elseif ($request.do -ceq 'register') {
        $made = $false
        try {
            $folder = $service.GetFolder('\' + $request.folder)
        } catch {
            if (-2147024894, -2147024893 -notcontains (Get-Code $_)) { throw }
            $folder = $service.GetFolder('\').CreateFolder($request.folder)
            $made = $true
        }
        try {
            $null = $folder.RegisterTask($request.name, $request.definition, $request.flags, $null, $null, 3)
        } catch {
            $problem = $_
            if ($made) { try { $service.GetFolder('\').DeleteFolder($request.folder, 0) } catch { } }
            throw $problem
        }
    } else {
        throw 'unknown request'
    }
} catch {
    $answer = @{ code = (Get-Code $_); at = $at }
}
$text = ConvertTo-Json -Compress -InputObject $answer
$text = [regex]::Replace($text, '[^\x20-\x7e]', { param($c) '\u{0:x4}' -f [int][char]$c.Value })
[Console]::Out.Write($text)
";

/// The Task Scheduler of this Windows account.
pub struct WindowsTaskScheduler {
    script: String,
    /// For one request, from starting PowerShell to its answer.
    limit: Duration,
}

impl Default for WindowsTaskScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsTaskScheduler {
    pub fn new() -> Self {
        Self {
            script: SCRIPT.into(),
            limit: Duration::from_secs(60),
        }
    }

    /// Windows PowerShell by its full path. It gets no `ALERT_MONITOR_*` variable,
    /// and only its own modules: those of PowerShell 7 do not work in it.
    fn command(&self) -> Result<Command, Problem> {
        let home = std::env::var_os("SystemRoot")
            .map(|windows| Path::new(&windows).join(r"System32\WindowsPowerShell\v1.0"))
            .filter(|home| home.is_absolute())
            .ok_or(Problem::NoAnswer("the Windows folder is not known"))?;
        let mut cmd = Command::new(home.join("powershell.exe"));
        cmd.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg(&self.script)
            .env("PSModulePath", home.join("Modules"))
            .env_remove(TOKEN_VAR);
        for (name, _) in std::env::vars_os() {
            let upper = name.to_string_lossy().to_ascii_uppercase();
            if upper.starts_with("ALERT_MONITOR_") {
                cmd.env_remove(name);
            }
        }
        Ok(cmd)
    }

    /// Everything PowerShell printed within the limit. At the limit it is ended
    /// together with whatever it started.
    fn answer(&self, request: String) -> Result<Vec<u8>, Problem> {
        const NOT_STARTED: Problem = Problem::NoAnswer("PowerShell could not be started");
        let deadline = Instant::now() + self.limit;
        let mut cmd = self.command()?;
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        process_tree::prepare(&mut cmd);
        let mut child = cmd.spawn().map_err(|_| NOT_STARTED)?;
        let Ok(tree) = ProcessTree::adopt(&child) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(NOT_STARTED);
        };
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        thread::spawn(move || {
            if let Some(mut pipe) = stdin {
                let _ = pipe.write_all(request.as_bytes());
            }
        });
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = stdout {
                let _ = pipe.read_to_end(&mut bytes);
            }
            let _ = send.send(bytes);
        });
        let bytes = receive.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        // The answer is complete or no longer awaited, so nothing needs to go on.
        tree.kill();
        let _ = child.kill();
        let _ = child.wait();
        bytes.map_err(|_| Problem::NoAnswer("it took too long"))
    }

    fn ask(&self, task: &str, mut request: Value) -> Result<Value, Problem> {
        const UNREADABLE: Problem = Problem::NoAnswer("PowerShell gave no readable answer");
        let (folder, name) = task
            .strip_prefix('\\')
            .and_then(|t| t.rsplit_once('\\'))
            .ok_or(Problem::NoAnswer("the task has no folder"))?;
        request["folder"] = folder.into();
        request["name"] = name.into();
        let bytes = self.answer(ascii(&request.to_string()))?;
        let answer: Value = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
        let code = answer["code"]
            .as_i64()
            .and_then(|c| i32::try_from(c).ok())
            .ok_or(UNREADABLE)?;
        match (code as u32, answer["at"].as_str()) {
            (0, None) => Ok(answer),
            (0, Some(_)) => Err(UNREADABLE),
            (code, at) => Err(match Problem::from_code(code) {
                Problem::NotFound if at != Some("task") => Problem::Failed(code),
                problem => problem,
            }),
        }
    }
}

/// JSON text in ASCII alone, so no code page can change it on the way.
fn ascii(json: &str) -> String {
    let mut text = String::with_capacity(json.len());
    for unit in json.encode_utf16() {
        match u8::try_from(unit) {
            Ok(b) if b.is_ascii() => text.push(b.into()),
            _ => {
                let _ = write!(text, "\\u{unit:04x}");
            }
        }
    }
    text
}

impl TaskScheduler for WindowsTaskScheduler {
    fn find(&self, task: &str) -> Result<Found, Problem> {
        let answer = self.ask(task, json!({ "do": "find" }))?;
        let (Some(definition), Some(last_result), Some(enabled)) = (
            answer["definition"].as_str(),
            answer["lastResult"].as_i64(),
            answer["enabled"].as_bool(),
        ) else {
            return Err(Problem::NoAnswer("the task could not be read"));
        };
        Ok(Found {
            definition: definition.into(),
            // Windows reports the same 32 bits as a signed number.
            last_result: last_result as u32,
            enabled,
        })
    }

    fn register(&self, task: &str, definition: &str, replace: bool) -> Result<(), Problem> {
        let flags = if replace { 4 } else { 2 };
        let request = json!({ "do": "register", "definition": definition, "flags": flags });
        self.ask(task, request).map(|_| ())
    }

    fn delete(&self, task: &str) -> Result<(), Problem> {
        self.ask(task, json!({ "do": "delete" })).map(|_| ())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const TOKEN: &str = "ghp_SECRETTOKEN1234567890";
    const DENIED: i32 = 0x8007_0005_u32 as i32;
    const OTHER: i32 = 0x8004_1326_u32 as i32;

    /// The fixed script with the COM object replaced by one that keeps tasks as
    /// files in a temporary folder. The real one is not even named in it.
    struct FakeCom(PathBuf);
    impl FakeCom {
        fn new() -> Self {
            static N: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "alert-com-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            fs::create_dir_all(dir.join("Someone")).unwrap();
            fs::write(dir.join("Someone/Else"), "other").unwrap();
            Self(dir)
        }
        /// `fail`: the methods that throw, with their error code.
        fn scheduler(&self, fail: &[(&str, i32)]) -> WindowsTaskScheduler {
            let real = "New-Object -ComObject Schedule.Service";
            assert_eq!(SCRIPT.matches(real).count(), 1);
            let script = SCRIPT.replace(real, "Get-FakeService");
            for word in ["Schedule.Service", "ComObject", "schtasks", "ScheduledTask"] {
                assert!(!script.contains(word), "{word}");
            }
            let fail: String = fail.iter().map(|(m, c)| format!("'{m}' = {c};")).collect();
            let fake = r#"
$store = 'STORE'
$fail = @{ FAIL }
function Stop-At($method) {
    if ($fail.ContainsKey($method)) {
        throw [Runtime.InteropServices.COMException]::new('Zugriff verweigert', $fail[$method])
    }
}
function Stop-Unless($exists) {
    if (-not $exists) { throw [IO.FileNotFoundException]::new('nicht gefunden') }
}
function Add-Methods($object, $methods) {
    foreach ($name in $methods.Keys) {
        $object | Add-Member -MemberType ScriptMethod -Name $name -Value $methods[$name]
    }
    $object
}
function Get-FakeFolder($path) {
    Add-Methods ([pscustomobject]@{ Dir = $path }) @{
        CreateFolder = { param($name) Stop-At 'CreateFolder'
            Get-FakeFolder (New-Item -ItemType Directory -Path (Join-Path $this.Dir $name)).FullName }
        DeleteFolder = { param($name, $flags) Remove-Item -LiteralPath (Join-Path $this.Dir $name) }
        GetTask = { param($name) Stop-At 'GetTask'
            $file = Join-Path $this.Dir $name
            Stop-Unless (Test-Path -LiteralPath $file)
            [pscustomobject]@{ Xml = [IO.File]::ReadAllText($file); LastTaskResult = -2147020576; Enabled = -not (Test-Path (Join-Path $store 'off')) } }
        RegisterTask = { param($name, $xml, $flags, $user, $password, $logon) Stop-At 'RegisterTask'
            if (($null -ne $user) -or ($null -ne $password) -or ($logon -ne 3)) { throw 'logon' }
            $file = Join-Path $this.Dir $name
            $wanted = if (Test-Path -LiteralPath $file) { 4 } else { 2 }
            if ($flags -ne $wanted) { throw 'flags' }
            $null = [xml]$xml
            [IO.File]::WriteAllText($file, $xml)
            [pscustomobject]@{ Noise = 'not part of the answer' } }
        DeleteTask = { param($name, $flags) Stop-At 'DeleteTask'
            $file = Join-Path $this.Dir $name
            Stop-Unless (Test-Path -LiteralPath $file)
            Remove-Item -LiteralPath $file }
    }
}
function Get-FakeService {
    Add-Methods ([pscustomobject]@{}) @{
        Connect = { Stop-At 'Connect' }
        GetFolder = { param($path) Stop-At 'GetFolder'
            $dir = Join-Path $store $path
            Stop-Unless (Test-Path -LiteralPath $dir)
            Get-FakeFolder $dir }
    }
}
"#;
            let store = self.0.to_str().unwrap().replace('\'', "''");
            let fake = fake.replace("STORE", &store).replace("FAIL", &fail);
            WindowsTaskScheduler {
                script: format!("{fake}{script}"),
                ..WindowsTaskScheduler::new()
            }
        }
        fn has(&self, path: &str) -> bool {
            self.0.join(path).exists()
        }
    }
    impl Drop for FakeCom {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn odd_definition(minutes: u64) -> (PathBuf, String) {
        let root = r#"C:\it's $(calc) `n & 專案 𠮷 $env:PATH {0} ;%PATH%\"#;
        let program = r"C:\a 'b' $(1) & c\alert-monitor-task.exe";
        let task = Task {
            root: root.into(),
            minutes,
            limit_seconds: 420,
        };
        let xml = task
            .definition(Path::new(program), "2027-01-05T09:00:00Z")
            .unwrap();
        assert_eq!(Task::read(&xml), Some(task));
        (root.into(), xml)
    }

    #[test]
    fn s_alert_06_10_values_reach_the_scheduler_unchanged() {
        let com = FakeCom::new();
        let s = com.scheduler(&[]);
        assert_eq!(s.find(TASK), Err(Problem::NotFound));
        let (root, first) = odd_definition(5);
        assert_eq!(s.register(TASK, &first, false), Ok(()));
        let (_, second) = odd_definition(60);
        assert_eq!(s.register(TASK, &second, true), Ok(()));
        let found = s.find(TASK).unwrap();
        assert_eq!(found.definition, second);
        assert_eq!(found.last_result, 0x8007_10E0);
        assert!(found.enabled);
        fs::write(com.0.join("off"), "").unwrap();
        assert!(!s.find(TASK).unwrap().enabled);
        assert_eq!(Task::read(&found.definition).unwrap().root, root);
        assert_eq!(s.delete(TASK), Ok(()));
        assert_eq!(s.delete(TASK), Err(Problem::NotFound));
        assert_eq!(s.find(TASK), Err(Problem::NotFound));
        assert!(com.has("Someone/Else"));
    }

    #[test]
    fn s_alert_06_12_error_codes_not_texts_decide() {
        let com = FakeCom::new();
        let (_, xml) = odd_definition(5);
        com.scheduler(&[]).register(TASK, &xml, false).unwrap();
        for (code, problem) in [
            (DENIED, Problem::Denied),
            (OTHER, Problem::Failed(OTHER as u32)),
            (0x8007_0003_u32 as i32, Problem::NotFound),
        ] {
            assert_eq!(com.scheduler(&[("GetTask", code)]).find(TASK), Err(problem));
        }
        let s = com.scheduler(&[("GetFolder", DENIED), ("DeleteTask", DENIED)]);
        assert_eq!(s.find(TASK), Err(Problem::Denied));
        let s = com.scheduler(&[("DeleteTask", DENIED)]);
        assert_eq!(s.delete(TASK), Err(Problem::Denied));
        // "Not found" says something about the task only once it was looked for.
        let missing = 0x8007_0002_u32;
        let s = com.scheduler(&[("Connect", missing as i32)]);
        assert_eq!(s.find(TASK), Err(Problem::Failed(missing)));
        assert_eq!(s.delete(TASK), Err(Problem::Failed(missing)));
        let s = com.scheduler(&[("RegisterTask", missing as i32)]);
        assert_eq!(s.register(TASK, &xml, true), Err(Problem::Failed(missing)));
        assert!(com.has("EluSlot/AlertMonitor"));
    }

    #[test]
    fn s_alert_06_10_failed_install_leaves_nothing_behind() {
        let (_, xml) = odd_definition(5);
        let com = FakeCom::new();
        let refusing = com.scheduler(&[("RegisterTask", DENIED)]);
        assert_eq!(refusing.register(TASK, &xml, false), Err(Problem::Denied));
        assert!(!com.has("EluSlot"), "the new folder is taken back");
        let refusing = com.scheduler(&[("CreateFolder", DENIED)]);
        assert_eq!(refusing.register(TASK, &xml, false), Err(Problem::Denied));
        assert!(!com.has("EluSlot"));

        // A folder that was there before stays, and so does the old task.
        com.scheduler(&[]).register(TASK, &xml, false).unwrap();
        let refusing = com.scheduler(&[("RegisterTask", DENIED)]);
        let (_, new) = odd_definition(60);
        assert_eq!(refusing.register(TASK, &new, true), Err(Problem::Denied));
        assert_eq!(com.scheduler(&[]).find(TASK).unwrap().definition, xml);
    }

    #[test]
    fn s_alert_06_10_powershell_is_started_with_fixed_text_only() {
        std::env::set_var("ALERT_MONITOR_T18_PROBE", TOKEN);
        let cmd = WindowsTaskScheduler::new().command().unwrap();
        std::env::remove_var("ALERT_MONITOR_T18_PROBE");
        let program = Path::new(cmd.get_program());
        assert!(program.is_absolute() && program.is_file(), "{program:?}");
        assert!(program.ends_with(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        let fixed = [
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            SCRIPT,
        ];
        assert_eq!(args, fixed);
        assert!(!SCRIPT.contains('"'), "would be quoted on the way");
        let env: Vec<_> = cmd.get_envs().collect();
        assert!(env.contains(&("ALERT_MONITOR_T18_PROBE".as_ref(), None)));
        assert!(!format!("{cmd:?}").contains(TOKEN));
        let modules = env.iter().find(|(k, _)| *k == "PSModulePath").unwrap();
        assert!(modules.1.unwrap().to_str().unwrap().contains("System32"));
    }

    #[test]
    fn s_alert_06_12_unusable_answers_are_reported() {
        for script in [
            "[Console]::Out.Write('no JSON')",
            "[Console]::Out.Write('{}')",
            "[Console]::Out.Write('{\"code\":0}'.Replace('0','9999999999'))",
            "exit 0",
            "exit 7",
        ] {
            let s = WindowsTaskScheduler {
                script: script.into(),
                ..WindowsTaskScheduler::new()
            };
            let result = s.delete(TASK);
            assert!(
                matches!(result, Err(Problem::NoAnswer(_))),
                "{script}: {result:?}"
            );
        }
        // An answer without the task is no answer to `find`.
        let s = WindowsTaskScheduler {
            script: "[Console]::Out.Write((@{ code = 0 } | ConvertTo-Json))".into(),
            ..WindowsTaskScheduler::new()
        };
        assert!(matches!(s.find(TASK), Err(Problem::NoAnswer(_))));
        assert_eq!(s.delete(TASK), Ok(()));
    }

    /// Never taken for an enabled task, nor for a missing one.
    #[test]
    fn s_alert_06_10_answer_without_enabled_is_unreadable() {
        for (enabled, is_read) in [("; enabled = $false", true), ("", false)] {
            let answer =
                format!("@{{ code = 0; definition = '<Task/>'; lastResult = 0{enabled} }}");
            let s = WindowsTaskScheduler {
                script: format!("[Console]::Out.Write(({answer} | ConvertTo-Json))"),
                ..WindowsTaskScheduler::new()
            };
            let found = s.find(TASK);
            if is_read {
                assert!(!found.unwrap().enabled);
            } else {
                assert_eq!(found, Err(Problem::NoAnswer("the task could not be read")));
            }
        }
    }

    #[test]
    fn s_alert_06_10_hanging_powershell_is_ended_with_its_children() {
        let com = FakeCom::new();
        // Held open, and so not deletable, for a minute unless `ping` is ended.
        let held = com.0.join("held");
        let s = WindowsTaskScheduler {
            script: format!(
                "Set-Location -LiteralPath '{}'; cmd /c 'ping -n 60 127.0.0.1 > held'",
                com.0.display()
            ),
            limit: Duration::from_secs(15),
        };
        let start = Instant::now();
        let result = s.find(TASK);
        assert_eq!(result, Err(Problem::NoAnswer("it took too long")));
        assert!(held.exists(), "the child never ran, so nothing was shown");
        while let Err(e) = fs::remove_file(&held) {
            let took = start.elapsed();
            assert!(took < Duration::from_secs(40), "still running: {e}");
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// The flag set in `process_tree::prepare`, seen from inside the child: it has a
    /// console of its own (not this process's) and that one has no window.
    #[test]
    fn s_alert_06_10_children_open_no_window() {
        let script = "$t = Add-Type -PassThru -Name W -Namespace T18 -MemberDefinition '\
             [DllImport(\"kernel32.dll\")] public static extern IntPtr GetConsoleWindow(); \
             [DllImport(\"kernel32.dll\")] public static extern uint \
             GetConsoleProcessList(uint[] list, uint size);'; \
             $window = [int]($t::GetConsoleWindow() -ne [IntPtr]::Zero); \
             $others = $t::GetConsoleProcessList((New-Object uint32[] 8), 8) - 1; \
             [Console]::Out.Write((@{ code = 10 * $window + $others } | ConvertTo-Json))";
        let s = WindowsTaskScheduler {
            script: script.into(),
            limit: Duration::from_secs(180),
        };
        assert_eq!(s.delete(TASK), Ok(()), "a window, or a shared console");
    }

    #[test]
    fn should_read_only_whole_durations() {
        for (text, seconds) in [
            ("PT5M", Some(300)),
            ("PT1H", Some(3600)),
            ("P1DT2H3M4S", Some(93_784)),
            ("PT420S", Some(420)),
            ("PT0S", Some(0)),
            ("PT", None),
            ("P", None),
            ("", None),
            ("PT5", None),
            ("PTM", None),
            ("PT1.5S", None),
            ("P1M", None),
            ("PT5M junk", None),
            ("PT99999999999999999999S", None),
            ("PT18446744073709551615H", None),
        ] {
            assert_eq!(duration_seconds(text), seconds, "{text}");
        }
    }
}
