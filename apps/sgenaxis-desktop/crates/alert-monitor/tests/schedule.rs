//! T18 (PD-ALERT-SCHEDULE-01): install, remove and show the Windows schedule.
//!
//! The Task Scheduler is always a list in memory. No test here starts the real
//! program with a schedule command that could reach the Windows Task Scheduler.
#![cfg(windows)]
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::github::FakeGitHub;
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::adapters::schedule::{Found, Problem, TaskScheduler, PROGRAM, TASK};
use eluslot_alert_monitor::ports::ClockPort;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

mod common;

const NOW: &str = "2027-01-05T09:00:00Z";
const TOKEN: &str = "ghp_SECRETTOKEN1234567890";
const OTHER: &str = r"\Someone\Else";
const NEVER_RAN: u32 = 0x41303;
/// What PowerShell, XML or a command line could trip over. `$(` and `%` are refused.
const ODD: &str = "it's $calc (x) `n & 專案 {0} ;$";

// ---- project folders ----

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alert-schedule-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    /// A project folder with usable settings, switched off.
    fn project(&self, name: &str) -> PathBuf {
        let root = self.0.join(name);
        let files = Files::under(&root);
        fs::create_dir_all(files.config.parent().unwrap()).unwrap();
        fs::create_dir_all(files.board.parent().unwrap()).unwrap();
        fs::write(&files.board, "{ \"items\": [] }").unwrap();
        fs::write(&files.baseline, json!({ "enabledAt": NOW }).to_string()).unwrap();
        common::empty_marks(&files.marks);
        settings(&root, 120, false);
        root
    }
    /// Every file below, with its bytes.
    fn all(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.insert(path.clone(), fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.0, &mut out);
        out
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn settings(root: &Path, budget: u64, on: bool) {
    let config = json!({
        "repo": "owner/name",
        "github_tick_budget_seconds": budget,
        "alert_monitor": { "enabled": on },
        "thresholds": {
            "in_progress": { "warn_minutes": 120, "severe_minutes": 240 },
            "review_qa": { "warn_minutes": 240, "severe_minutes": 720 }
        }
    });
    fs::write(Files::under(root).config, config.to_string()).unwrap();
}

fn last_run(root: &Path, scheduled: Value, manual: Value) {
    let runs = json!({ "scheduled": scheduled, "manual": manual });
    fs::write(Files::under(root).last_run, runs.to_string()).unwrap();
}

fn a_run(token_set: bool, code: u8, reason: &str) -> Value {
    json!({
        "at": "2027-01-05T08:45:00Z", "exitCode": code, "reason": reason, "judged": "local",
        "degraded": code == 3, "skippedCards": 0, "notWrittenCards": 0,
        "tokenSet": token_set, "tokenUsable": token_set
    })
}

// ---- the machine ----

#[derive(Default)]
struct Tasks {
    list: BTreeMap<String, Found>,
    changes: Vec<&'static str>,
    refuse: Option<Problem>,
}

/// In-memory task list that answers like the Task Scheduler.
#[derive(Clone, Default)]
struct FakeTaskScheduler(Rc<RefCell<Tasks>>);
impl TaskScheduler for FakeTaskScheduler {
    fn find(&self, task: &str) -> Result<Found, Problem> {
        let tasks = self.0.borrow();
        match tasks.refuse {
            Some(why) => Err(why),
            None => tasks.list.get(task).cloned().ok_or(Problem::NotFound),
        }
    }
    fn register(&self, task: &str, definition: &str, replace: bool) -> Result<(), Problem> {
        let mut tasks = self.0.borrow_mut();
        tasks.changes.push("register");
        if let Some(why) = tasks.refuse {
            return Err(why);
        }
        if tasks.list.contains_key(task) != replace {
            return Err(Problem::Failed(0x8007_00B7));
        }
        let found = Found {
            definition: definition.into(),
            last_result: NEVER_RAN,
            enabled: true,
        };
        tasks.list.insert(task.into(), found);
        Ok(())
    }
    fn delete(&self, task: &str) -> Result<(), Problem> {
        let mut tasks = self.0.borrow_mut();
        tasks.changes.push("delete");
        match tasks.refuse {
            Some(why) => Err(why),
            None => tasks.list.remove(task).map(|_| ()).ok_or(Problem::NotFound),
        }
    }
}

struct At;
impl ClockPort for At {
    fn now_rfc3339(&self) -> String {
        NOW.into()
    }
}

struct Machine {
    tasks: FakeTaskScheduler,
    program: PathBuf,
    token: Option<String>,
}
impl Machine {
    /// Both programs lie in a folder of their own; a task of someone else exists.
    fn new(folder: &Folder) -> Self {
        let bin = folder.0.join("bin & more");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join(PROGRAM), "").unwrap();
        let tasks = FakeTaskScheduler::default();
        let other = Found {
            definition: "<Task/>".into(),
            last_result: 0,
            enabled: true,
        };
        tasks.0.borrow_mut().list.insert(OTHER.into(), other);
        Self {
            tasks,
            program: bin.join("alert-monitor.exe"),
            token: Some(TOKEN.into()),
        }
    }
    /// `schedule <args>`: exit code and everything printed, which never holds the token.
    fn schedule(&self, args: &[&str], root: Option<&Path>) -> (u8, String) {
        let mut all: Vec<OsString> = vec!["schedule".into()];
        all.extend(args.iter().map(OsString::from));
        if let Some(root) = root {
            all.extend(["--root".into(), root.into()]);
        }
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&all, self, &mut out, &mut err);
        let text = String::from_utf8([out, err].concat()).unwrap();
        assert!(!text.contains(TOKEN), "{text}");
        (code, text)
    }
    fn install(&self, root: &Path, minutes: &str) -> (u8, String) {
        self.schedule(&["install", "--every-minutes", minutes], Some(root))
    }
    fn status(&self) -> String {
        let before = self.tasks.0.borrow().changes.len();
        let (code, text) = self.schedule(&["status"], None);
        assert_eq!(code, 0, "{text}");
        assert_eq!(self.tasks.0.borrow().changes.len(), before);
        text
    }
    fn definition(&self) -> String {
        self.tasks.0.borrow().list[TASK].definition.clone()
    }
    fn changes(&self) -> Vec<&'static str> {
        self.tasks.0.borrow().changes.clone()
    }
    fn names(&self) -> Vec<String> {
        self.tasks.0.borrow().list.keys().cloned().collect()
    }
    /// What the user can do in the Task Scheduler.
    fn disable(&self) {
        self.tasks
            .0
            .borrow_mut()
            .list
            .get_mut(TASK)
            .unwrap()
            .enabled = false;
    }
    fn refuse(&self, why: Option<Problem>) {
        self.tasks.0.borrow_mut().refuse = why;
    }
}
impl Outside for Machine {
    type Board = BoardJsonFile;
    type GitHub = FakeGitHub;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(At)
    }
    fn token(&self) -> Option<String> {
        self.token.clone()
    }
    fn board(&self, _: &Path, _: Rc<dyn ClockPort>) -> BoardJsonFile {
        unreachable!("a schedule command has no business with the board")
    }
    fn github(&self, _: &str, _: Option<String>) -> FakeGitHub {
        unreachable!("a schedule command has no business with GitHub")
    }
    fn scheduler(&self) -> Box<dyn TaskScheduler> {
        Box::new(self.tasks.clone())
    }
    fn program(&self) -> Option<PathBuf> {
        Some(self.program.clone())
    }
}

/// Values of the named elements, as the XML reader of Windows understands them.
fn read_xml(folder: &Folder, xml: &str, names: &[&str]) -> Vec<String> {
    let file = folder.0.join("definition.xml");
    fs::write(&file, xml).unwrap();
    let script = "$x = New-Object Xml.XmlDocument; $x.PreserveWhitespace = $true; \
         $x.Load($env:XML_FILE); foreach ($n in $env:XML_NAMES.Split(',')) { \
         $e = $x.GetElementsByTagName($n); if ($e.Count -ne 1) { throw $n }; \
         ($e[0].InnerText.ToCharArray() | ForEach-Object { [int]$_ }) -join ' ' }";
    let done = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("XML_FILE", &file)
        .env("XML_NAMES", names.join(","))
        .output()
        .unwrap();
    fs::remove_file(&file).unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let text = String::from_utf8(done.stdout).unwrap();
    text.lines()
        .map(|line| {
            let units: Vec<u16> = line.split(' ').map(|n| n.parse().unwrap()).collect();
            String::from_utf16(&units).unwrap()
        })
        .collect()
}

// ---- install ----

#[test]
fn s_alert_06_10_install_registers_one_task() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    let before = folder.all();
    let (code, text) = m.install(&root, "15");
    assert_eq!(code, 0, "{text}");
    let first = m.definition();
    assert_eq!(m.names(), [TASK, OTHER]);
    let (code, text) = m.install(&root, "30");
    assert_eq!(code, 0, "{text}");
    assert_eq!(m.names(), [TASK, OTHER]);
    assert_eq!(folder.all(), before, "installing writes no file");

    let names = [
        "Interval",
        "StartBoundary",
        "Command",
        "Arguments",
        "LogonType",
        "RunLevel",
        "MultipleInstancesPolicy",
        "StartWhenAvailable",
        "ExecutionTimeLimit",
        "DisallowStartIfOnBatteries",
        "StopIfGoingOnBatteries",
    ];
    let program = m.program.with_file_name(PROGRAM);
    let arguments = format!("tick --root \"{}\" --scheduled", root.display());
    let wanted = [
        "PT30M",
        NOW,
        program.to_str().unwrap(),
        &arguments,
        "InteractiveToken",
        "LeastPrivilege",
        "IgnoreNew",
        "true",
        "PT420S",
        "false",
        "false",
    ];
    assert_eq!(read_xml(&folder, &m.definition(), &names), wanted);
    assert_eq!(read_xml(&folder, &first, &["Interval"]), ["PT15M"]);
    for word in ["Password", "HighestAvailable", "<Duration>"] {
        assert!(!m.definition().contains(word), "{word}");
    }
}

#[test]
fn s_alert_06_10_definition_escapes_and_has_no_token() {
    let folder = Folder::new();
    let m = Machine::new(&folder);
    // A folder ending in a backslash would swallow the closing quote.
    for (name, end) in [(ODD, ""), ("plain", "\\"), ("two words", "\\\\")] {
        folder.project(name);
        let root = PathBuf::from(format!("{}{end}", folder.0.join(name).display()));
        let (code, text) = m.install(&root, "5");
        assert_eq!(code, 0, "{text}");
        let xml = m.definition();
        assert!(!xml.contains(TOKEN));
        let read = read_xml(&folder, &xml, &["Command", "Arguments"]);
        assert_eq!(read[0], m.program.with_file_name(PROGRAM).to_str().unwrap());
        assert!(m.status().contains(root.to_str().unwrap()));

        // The real program finds the folder in exactly this command line.
        let done = Command::new(env!("CARGO_BIN_EXE_alert-monitor-task"))
            .raw_arg(&read[1])
            .current_dir(std::env::temp_dir())
            .env_remove(TOKEN_VAR)
            .output()
            .unwrap();
        let said = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
        assert_eq!(done.status.code(), Some(0), "{said}");
        assert!(said.contains("The monitor is off"), "{said}");
        assert_eq!(m.schedule(&["remove"], None).0, 0);
    }
}

/// What the schedule starts checks the project folder first, like `tick` by hand.
#[test]
fn s_alert_06_10_scheduled_run_checks_the_folder_first() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    settings(&root, 120, true);
    let files = Files::under(&root);
    fs::write(&files.baseline, "{\"enabledAt\":\"2026-01-05T09:00:00Z\"}").unwrap();
    let board = json!({ "version": 1, "project": "p", "updatedAt": NOW, "items": [{
        "id": "T-1", "level": "Task", "title": "t", "status": "In Progress", "light": "Green",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-05T10:00:00Z"
    }] });
    fs::write(&files.board, board.to_string()).unwrap();
    assert_eq!(m.install(&root, "15").0, 0);
    let line = &read_xml(&folder, &m.definition(), &["Arguments"])[0];
    let start = || {
        common::isolate();
        let done = Command::new(env!("CARGO_BIN_EXE_alert-monitor-task"))
            .raw_arg(line)
            .env_remove(TOKEN_VAR)
            // The temporary folder may itself lie in somebody's git folder.
            .env("GIT_CEILING_DIRECTORIES", &folder.0)
            .output()
            .unwrap();
        let runs: Value = serde_json::from_slice(&fs::read(&files.last_run).unwrap()).unwrap();
        (done.status.code(), runs["scheduled"].clone())
    };
    let (code, run) = start();
    assert_eq!((code, &run["judged"]), (Some(5), &json!("none")), "{run}");
    assert!(!files.observed.exists());

    common::plain_main(&root);
    let (code, run) = start();
    assert_eq!((code, &run["judged"]), (Some(0), &json!("local")), "{run}");
    let observed = fs::read_to_string(&files.observed).unwrap();
    assert!(observed.contains("T-1"), "{observed}");

    common::git(&root, &["switch", "-q", "-c", "other"]);
    let (code, run) = start();
    assert_eq!((code, &run["judged"]), (Some(5), &json!("none")), "{run}");
    assert_eq!(fs::read_to_string(&files.observed).unwrap(), observed);
    assert_eq!(fs::read_to_string(&files.board).unwrap(), board.to_string());
}

#[test]
fn s_alert_06_10_other_root_or_bad_interval_refused() {
    let folder = Folder::new();
    let (a, b, m) = (
        folder.project("a"),
        folder.project("b"),
        Machine::new(&folder),
    );
    for minutes in [
        "0",
        "4",
        "61",
        "-5",
        "+5",
        "7.5",
        "ten",
        "",
        "300",
        "99999999999",
    ] {
        let (code, text) = m.install(&a, minutes);
        assert_eq!(code, 1, "{minutes}: {text}");
        assert!(text.contains("--every-minutes"), "{text}");
    }
    assert!(m.changes().is_empty());

    assert_eq!(m.install(&a, "15").0, 0);
    let installed = m.definition();
    for args in [&["install"][..], &["install", "--dry-run"]] {
        let (code, text) = m.schedule(args, Some(&b));
        assert_eq!(code, 1, "{text}");
        assert!(text.contains("schedule remove"), "{text}");
        assert!(text.contains(a.to_str().unwrap()), "{text}");
    }
    // The same folder written differently is not another folder.
    let same = a.to_str().unwrap().to_uppercase().replace('\\', "/");
    assert_eq!(
        m.schedule(&["install", "--dry-run"], Some(Path::new(&same)))
            .0,
        0
    );
    // A project folder that is gone still holds the schedule.
    fs::remove_dir_all(&a).unwrap();
    assert_eq!(m.install(&b, "15").0, 1);
    assert_eq!(m.definition(), installed);
    assert_eq!(m.changes(), ["register"]);
}

#[test]
fn s_alert_06_10_unreadable_task_is_not_overwritten() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    m.install(&root, "15");
    let good = m.definition();
    let args = "tick --root &quot;";
    for bad in [
        "<Task/>".to_string(),
        good.replace(args, "&quot;"),
        good.replace(" --scheduled", &format!(" --token {TOKEN}")),
        good.replace("</Arguments>", "</Arguments><Arguments/>"),
        good.replace("PT15M", "often"),
    ] {
        assert_ne!(bad, good);
        let found = Found {
            definition: bad.clone(),
            last_result: 0,
            enabled: true,
        };
        m.tasks.0.borrow_mut().list.insert(TASK.into(), found);
        let (code, text) = m.install(&root, "15");
        assert_eq!(code, 1, "{text}");
        assert!(text.contains("schedule remove"), "{text}");
        assert_eq!(m.definition(), bad);
        let status = m.status();
        assert!(status.contains("cannot be read"), "{status}");
        assert!(!status.contains("not installed"), "{status}");
    }
    assert_eq!(m.schedule(&["remove"], None).0, 0);
    assert_eq!(m.names(), [OTHER]);
}

#[test]
fn s_alert_06_10_interval_bounds() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    for minutes in ["5", "6", "59", "60"] {
        assert_eq!(m.install(&root, minutes).0, 0, "{minutes}");
        assert!(m.definition().contains(&format!(">PT{minutes}M<")));
        assert!(m.status().contains(&format!("every {minutes} minutes")));
    }
    assert_eq!(m.schedule(&["install"], Some(&root)).0, 0);
    assert!(m.definition().contains(">PT15M<"));
}

#[test]
fn s_alert_06_10_install_needs_settings_and_program() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    let config = Files::under(&root).config;
    let good = fs::read_to_string(&config).unwrap();
    // The longest budget still has to fit the five minutes on top.
    settings(&root, u64::MAX, false);
    let (code, text) = m.install(&root, "15");
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("github_tick_budget_seconds"), "{text}");
    fs::write(&config, good.replace("severe_minutes", "severe")).unwrap();
    let (code, text) = m.install(&root, "15");
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("severe"), "{text}");
    fs::remove_file(&config).unwrap();
    assert_eq!(m.install(&root, "15").0, 1);

    fs::write(&config, good).unwrap();
    fs::remove_file(m.program.with_file_name(PROGRAM)).unwrap();
    for args in [&["install"][..], &["install", "--dry-run"]] {
        let (code, text) = m.schedule(args, Some(&root));
        assert_eq!(code, 1, "{text}");
        assert!(text.contains(PROGRAM), "{text}");
    }
    assert!(m.changes().is_empty());
}

#[test]
fn s_alert_06_10_unusable_arguments_exit_1() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    let root = root.to_str().unwrap();
    for (args, word) in [
        (vec![], "install"),
        (vec!["start"], "install"),
        (vec!["install"], "--root"),
        (vec!["install", "--root"], "--root"),
        (vec!["install", "--root", "project"], "absolute"),
        (vec!["install", "--root", root, "--root", root], "--root"),
        (
            vec!["install", "--root", root, "--every-minutes"],
            "--every-minutes",
        ),
        (
            vec![
                "install",
                "--root",
                root,
                "--every-minutes",
                "5",
                "--every-minutes",
                "6",
            ],
            "--every-minutes",
        ),
        (vec!["install", "--root", root, "--dryrun"], "--dry-run"),
        (vec!["install", "--root", root, TOKEN], "--dry-run"),
        (vec!["remove", "--every-minutes", "5"], "--dry-run"),
        (vec!["remove", "--root", root], "--dry-run"),
        (vec!["status", "--dry-run"], "status"),
    ] {
        let (code, text) = m.schedule(&args, None);
        assert_eq!(code, 1, "{args:?}: {text}");
        assert!(text.contains(word), "{args:?}: {text}");
    }
    assert!(m.changes().is_empty());
}

/// Windows replaces `$(Arg0)` and may replace `%NAME%` when it starts the task, so the
/// run would get another path than the one shown.
#[test]
fn s_alert_06_10_paths_with_variables_are_refused() {
    let folder = Folder::new();
    let plain = folder.project("project");
    let refuse = |m: &Machine, root: &Path, part: &str| {
        // The Task Scheduler is not even asked: that would give exit 2.
        m.refuse(Some(Problem::Denied));
        for args in [&["install"][..], &["install", "--dry-run"]] {
            let (code, text) = m.schedule(args, Some(root));
            assert_eq!(code, 1, "{root:?}: {text}");
            for word in [part, "$(", "%", "replace", "rename"] {
                assert!(text.to_lowercase().contains(word), "{word}: {text}");
            }
        }
        assert!(m.changes().is_empty());
        m.refuse(None);
    };
    let m = Machine::new(&folder);
    for name in ["$(Arg0)", "a $(x", "100%", "%TEMP%", "a%b"] {
        refuse(&m, &folder.project(name), "project folder");
        let mut m = Machine::new(&folder);
        let bin = folder.0.join(format!("bin {name}"));
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join(PROGRAM), "").unwrap();
        m.program = bin.join("alert-monitor.exe");
        refuse(&m, &plain, "program folder");
    }
    // Neither character alone starts a variable.
    for name in ["$", "a$b", "(x)", "$ (x)", "$[x]"] {
        assert_eq!(m.install(&folder.project(name), "15").0, 0, "{name}");
        assert_eq!(m.schedule(&["remove"], None).0, 0);
    }
}

/// The schema allows 260 characters for the program (`pathType`).
#[test]
fn s_alert_06_10_too_long_program_path_is_refused() {
    let folder = Folder::new();
    let root = folder.project("project");
    for (length, code) in [(260, 0), (261, 1), (300, 1)] {
        let mut m = Machine::new(&folder);
        let mut bin = folder.0.join("long");
        let missing = |bin: &Path| {
            let path = bin.join(PROGRAM).to_str().unwrap().encode_utf16().count();
            length - path
        };
        while missing(&bin) > 100 {
            bin.push("d".repeat(50));
        }
        bin.push("e".repeat(missing(&bin) - 1));
        assert_eq!(missing(&bin), 0);
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join(PROGRAM), "").unwrap();
        m.program = bin.join("alert-monitor.exe");
        if code == 1 {
            // The Task Scheduler is not even asked: that would give exit 2.
            m.refuse(Some(Problem::Denied));
        }
        for args in [&["install", "--dry-run"][..], &["install"]] {
            let (ended, text) = m.schedule(args, Some(&root));
            assert_eq!(ended, code, "{length}: {text}");
            for word in ["program", "260", "Nothing was changed", "install again"] {
                assert!(code == 0 || text.contains(word), "{word}: {text}");
            }
        }
        assert_eq!(m.changes().is_empty(), code == 1, "{length}");
    }
}

/// Characters are counted as Windows counts them (UTF-16), not as bytes and not as
/// written signs: 資 is one of them and three bytes, 𠮷 is two of them and four bytes.
#[test]
fn s_alert_06_10_program_path_length_counts_utf16() {
    let folder = Folder::new();
    let root = folder.project("project");
    let units = |p: &Path| p.to_str().unwrap().encode_utf16().count();
    for sign in ['資', '𠮷'] {
        for (length, code) in [(259, 0), (260, 0), (261, 1)] {
            let mut m = Machine::new(&folder);
            let mut bin = folder.0.join("signs");
            for _ in 0..2 {
                bin.push(String::from(sign).repeat(20));
            }
            bin.push("e".repeat(length - units(&bin.join(PROGRAM)) - 1));
            let program = bin.join(PROGRAM);
            assert_eq!(units(&program), length);
            let text = program.to_str().unwrap();
            assert!(text.len() > 261 && (sign == '資' || text.chars().count() < 260));
            fs::create_dir_all(&bin).unwrap();
            fs::write(&program, "").unwrap();
            m.program = bin.join("alert-monitor.exe");
            let (ended, text) = m.schedule(&["install"], Some(&root));
            assert_eq!(ended, code, "{sign}, {length}: {text}");
            assert_eq!(m.changes().is_empty(), code == 1, "{sign}, {length}");
        }
    }
}

/// Child elements in the order of the official schema, `sequence` where the order
/// counts and `all` where it does not:
/// <https://learn.microsoft.com/en-us/windows/win32/taskschd/task-scheduler-schema>
/// (`taskType`, `triggerBaseType`, `timeTriggerType`, `repetitionType`, `principalType`,
/// `settingsType`, `execType`). Only what is listed there may be used.
const SCHEMA: [(&str, &str, &[&str]); 9] = [
    (
        "Task",
        "all",
        &[
            "RegistrationInfo",
            "Triggers",
            "Settings",
            "Data",
            "Principals",
            "Actions",
        ],
    ),
    ("Triggers", "sequence", &["TimeTrigger"]),
    (
        "TimeTrigger",
        "sequence",
        &[
            "Enabled",
            "StartBoundary",
            "EndBoundary",
            "Repetition",
            "ExecutionTimeLimit",
            "RandomDelay",
        ],
    ),
    (
        "Repetition",
        "all",
        &["Interval", "Duration", "StopAtDurationEnd"],
    ),
    ("Principals", "sequence", &["Principal"]),
    (
        "Principal",
        "all",
        &[
            "UserId",
            "LogonType",
            "GroupId",
            "DisplayName",
            "RunLevel",
            "ProcessTokenSidType",
            "RequiredPrivileges",
        ],
    ),
    (
        "Settings",
        "all",
        &[
            "AllowStartOnDemand",
            "RestartOnFailure",
            "MultipleInstancesPolicy",
            "DisallowStartIfOnBatteries",
            "StopIfGoingOnBatteries",
            "AllowHardTerminate",
            "StartWhenAvailable",
            "NetworkProfileName",
            "RunOnlyIfNetworkAvailable",
            "WakeToRun",
            "Enabled",
            "Hidden",
            "DeleteExpiredTaskAfter",
            "IdleSettings",
            "NetworkSettings",
            "ExecutionTimeLimit",
            "Priority",
            "RunOnlyIfIdle",
            "UseUnifiedSchedulingEngine",
            "DisallowStartOnRemoteAppSession",
        ],
    ),
    ("Actions", "sequence", &["Exec"]),
    ("Exec", "all", &["Command", "Arguments", "WorkingDirectory"]),
];

#[test]
fn s_alert_06_10_definition_follows_the_schema_order() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    m.install(&root, "15");
    // The definition holds no comments, no empty elements and no `<` inside texts.
    let xml = m.definition();
    let (mut open, mut children) = (Vec::new(), BTreeMap::<&str, Vec<&str>>::new());
    for tag in xml.split('<').skip(1) {
        let name = tag.split([' ', '>']).next().unwrap();
        if let Some(name) = name.strip_prefix('/') {
            assert_eq!(open.pop(), Some(name));
            continue;
        }
        if let Some(parent) = open.last() {
            children.entry(parent).or_default().push(name);
        }
        open.push(name);
    }
    assert!(open.is_empty());
    assert_eq!(children.len(), SCHEMA.len(), "{children:?}");
    for (parent, kind, known) in SCHEMA {
        let place = |name: &&str| {
            let place = known.iter().position(|k| k == name);
            place.unwrap_or_else(|| panic!("{name} is not allowed in {parent}"))
        };
        let places: Vec<usize> = children[parent].iter().map(place).collect();
        let mut wanted = places.clone();
        wanted.sort_unstable();
        wanted.dedup();
        assert_eq!(places.len(), wanted.len(), "{parent} repeats an element");
        if kind == "sequence" {
            assert_eq!(places, wanted, "{parent}: {:?}", children[parent]);
        }
    }
}

// ---- status ----

#[test]
fn s_alert_06_10_disabled_is_not_just_installed() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    m.install(&root, "15");
    let schedule = |m: &Machine| m.status().lines().next().unwrap().to_string();
    assert!(!m.status().contains("disabled"), "{}", m.status());

    m.disable();
    let line = schedule(&m);
    for part in ["installed, but disabled", TASK, "schedule install"] {
        assert!(line.contains(part), "{part}: {line}");
    }
    let before = m.definition();
    let (code, text) = m.schedule(&["install", "--dry-run"], Some(&root));
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("is disabled") && text.contains("would enable it again"),
        "{text}"
    );
    assert_eq!(m.definition(), before);
    assert!(schedule(&m).contains("disabled"));

    let (code, text) = m.install(&root, "15");
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("was disabled") && text.contains("enabled again"),
        "{text}"
    );
    assert!(!schedule(&m).contains("disabled"));
    let (_, text) = m.install(&root, "15");
    assert!(!text.contains("disabled"), "{text}");

    // The user can also switch off only the trigger; the task as a whole stays enabled.
    for (trigger, disabled) in [
        ("<Enabled>false</Enabled>", true),
        ("<Enabled> 0 </Enabled>", true),
        ("<Enabled>true</Enabled>", false),
        // Windows may add an id to the trigger.
        ("id <Enabled>false</Enabled>", true),
        ("id <Enabled>true</Enabled>", false),
        // Not the trigger's.
        ("before <Enabled>false</Enabled>", false),
        ("after <Enabled>false</Enabled>", false),
    ] {
        let (start, open, close) = ("<StartBoundary>", "<TimeTrigger>", "</TimeTrigger>");
        let (place, inner) = trigger.split_once(' ').unwrap_or(("", trigger));
        let changed = match place {
            "id" => before
                .replace(open, "<TimeTrigger id=\"T1\">")
                .replace(start, &format!("{inner}{start}")),
            "before" => before.replace(open, &format!("{inner}{open}")),
            "after" => before.replace(close, &format!("{close}{inner}")),
            _ => before.replace(start, &format!("{trigger}{start}")),
        };
        assert!(changed.contains(inner), "{changed}");
        assert_eq!(changed.contains("id=\"T1\""), place == "id");
        m.tasks
            .0
            .borrow_mut()
            .list
            .get_mut(TASK)
            .unwrap()
            .definition = changed;
        assert_eq!(schedule(&m).contains("disabled"), disabled, "{trigger}");
        let (_, text) = m.schedule(&["install", "--dry-run"], Some(&root));
        assert_eq!(
            text.contains("would enable it again"),
            disabled,
            "{trigger}: {text}"
        );
    }

    // Also when nothing else can be read.
    m.tasks
        .0
        .borrow_mut()
        .list
        .get_mut(TASK)
        .unwrap()
        .definition = "<Task/>".into();
    m.disable();
    assert!(m.status().contains("disabled"), "{}", m.status());
}

/// <https://learn.microsoft.com/en-us/windows/win32/taskschd/task-scheduler-error-and-success-constants>
#[test]
fn s_alert_06_10_result_codes_are_explained() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    m.install(&root, "15");
    for (code, line) in [
        (0, "Last result: 0x0"),
        (6, "Last result: 0x6"),
        (0x41301, "Last result: 0x41301, running now"),
        (0x41302, "Last result: 0x41302, the task is disabled"),
        (0x41303, "Last result: 0x41303, has not run yet"),
        (
            0x41306,
            "Last result: 0x41306, the last run was ended before it was done",
        ),
    ] {
        m.tasks
            .0
            .borrow_mut()
            .list
            .get_mut(TASK)
            .unwrap()
            .last_result = code;
        let text = m.status();
        assert!(text.lines().any(|l| l == line), "{line}: {text}");
    }
}

#[test]
fn s_alert_06_10_status_uses_scheduled_run() {
    let folder = Folder::new();
    let (root, mut m) = (folder.project("project"), Machine::new(&folder));
    m.install(&root, "15");
    let line = |m: &Machine| {
        let text = m.status();
        let mut hits = text.lines().filter(|l| l.contains("token"));
        let line = hits.next().expect("token line").to_string();
        assert!(hits.next().is_none(), "{text}");
        line
    };
    assert!(line(&m).ends_with("unknown"), "{}", line(&m));
    last_run(&root, Value::Null, a_run(true, 0, "done"));
    assert!(line(&m).ends_with("unknown"));
    last_run(&root, a_run(false, 0, "done"), Value::Null);
    assert!(line(&m).ends_with("not set"));
    m.token = None;
    last_run(&root, a_run(true, 0, "done"), Value::Null);
    assert!(line(&m).ends_with(": set"), "{}", line(&m));
    last_run(&root, a_run(true, 0, "done"), a_run(false, 3, "manual"));
    assert!(line(&m).ends_with(": set"));
    fs::write(Files::under(&root).last_run, "damaged").unwrap();
    assert!(line(&m).ends_with("unknown"));
}

#[test]
fn s_alert_06_10_status_shows_everything_and_writes_nothing() {
    let folder = Folder::new();
    let (root, m) = (folder.project(ODD), Machine::new(&folder));
    assert!(m.status().contains("not installed"));
    m.install(&root, "20");
    assert!(m.status().contains("has not run yet"));
    let files = Files::under(&root);
    settings(&root, 120, true);
    last_run(
        &root,
        a_run(true, 3, "GitHub was needed"),
        a_run(true, 5, "by hand\u{1b}[2J"),
    );
    let state = json!({
        "lastSuccessTick": "2027-01-05T07:00:00Z",
        "degraded": { "at": "2027-01-05T08:45:00Z", "reason": "no answer" }
    });
    fs::write(&files.state, state.to_string()).unwrap();
    m.tasks
        .0
        .borrow_mut()
        .list
        .get_mut(TASK)
        .unwrap()
        .last_result = 3;
    let before = folder.all();
    let text = m.status();
    assert_eq!(folder.all(), before);
    for part in [
        TASK,
        root.to_str().unwrap(),
        "every 20 minutes",
        "0x3",
        "Switch: on",
        "Baseline: usable",
        "exit code 3: GitHub was needed",
        "exit code 5: by hand",
        "2027-01-05T07:00:00Z",
        "no answer",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains('\u{1b}'));

    // Unusable files are named, not repaired, and the rest is still shown.
    for path in [
        &files.config,
        &files.baseline,
        &files.state,
        &files.last_run,
    ] {
        fs::write(path, format!("{{ {TOKEN}")).unwrap();
    }
    let before = folder.all();
    let text = m.status();
    assert_eq!(folder.all(), before);
    for part in [
        "config:",
        "baseline is not readable",
        "monitor state",
        "last-run.json",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("Switch: off"), "{text}");
}

#[test]
fn s_alert_06_10_status_asks_to_reinstall() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    m.install(&root, "15");
    let asks = |m: &Machine| m.status().contains("schedule install");
    assert!(!asks(&m));
    settings(&root, 119, false);
    assert!(!asks(&m), "a shorter limit is no problem");
    settings(&root, 121, false);
    assert!(asks(&m));
    m.install(&root, "15");
    assert!(m.definition().contains(">PT421S<"));
    assert!(!asks(&m));
    // Windows may write the same time differently.
    for (limit, short) in [
        ("PT7M1S", false),
        ("PT1H", false),
        ("P1DT1S", false),
        ("PT7M", true),
    ] {
        let found = Found {
            definition: m.definition().replace("PT421S", limit),
            last_result: 0,
            enabled: true,
        };
        let changed = Machine::new(&folder);
        changed.tasks.0.borrow_mut().list.insert(TASK.into(), found);
        assert_eq!(asks(&changed), short, "{limit}");
    }
}

// ---- dry run ----

#[test]
fn s_alert_06_11_dry_run_changes_nothing() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    let files = folder.all();
    let install = ["install", "--every-minutes", "5", "--dry-run"];

    let (code, text) = m.schedule(&install, Some(&root));
    assert_eq!(code, 0, "{text}");
    for part in ["Dry run", "create", TASK, "PT5M", root.to_str().unwrap()] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(m.names(), [OTHER]);
    assert!(m.changes().is_empty());

    let (code, text) = m.schedule(&["remove", "--dry-run"], None);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("nothing to remove"), "{text}");

    m.install(&root, "15");
    let installed = m.definition();
    let (code, text) = m.schedule(&install, Some(&root));
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("replace") && text.contains("PT5M"), "{text}");
    let (code, text) = m.schedule(&["remove", "--dry-run"], None);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("Dry run") && text.contains(TASK), "{text}");
    assert_eq!(m.definition(), installed);
    assert_eq!(m.changes(), ["register"]);
    assert_eq!(folder.all(), files);
}

// ---- remove ----

#[test]
fn s_alert_06_12_remove_only_own_task() {
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    m.install(&root, "15");
    let before = folder.all();
    let (code, text) = m.schedule(&["remove"], None);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("removed"), "{text}");
    assert_eq!(m.names(), [OTHER]);
    assert!(m.status().contains("not installed"));
    let (code, text) = m.schedule(&["remove"], None);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("nothing to remove"), "{text}");
    assert_eq!(m.names(), [OTHER]);
    assert_eq!(folder.all(), before);
    // Another folder can have the schedule now.
    assert_eq!(m.install(&folder.project("b"), "15").0, 0);
}

#[test]
fn s_alert_06_12_absent_is_not_denied() {
    for (code, problem) in [
        (0x8007_0002, Problem::NotFound),
        (0x8007_0003, Problem::NotFound),
        (0x8007_0005, Problem::Denied),
        (0x8004_1326, Problem::Failed(0x8004_1326)),
    ] {
        assert_eq!(Problem::from_code(code), problem);
    }
    let folder = Folder::new();
    let (root, m) = (folder.project("project"), Machine::new(&folder));
    for (why, word) in [
        (Problem::Denied, "0x80070005"),
        (Problem::Failed(0x8004_1326), "0x80041326"),
        (Problem::NoAnswer("it took too long"), "it took too long"),
    ] {
        m.refuse(Some(why));
        for args in [
            &["status"][..],
            &["remove"],
            &["remove", "--dry-run"],
            &["install"],
            &["install", "--dry-run"],
        ] {
            let root = (args[0] == "install").then_some(root.as_path());
            let (code, text) = m.schedule(args, root);
            assert_eq!(code, 2, "{args:?}: {text}");
            assert!(text.contains(word), "{args:?}: {text}");
            for wrong in [
                "not installed",
                "nothing to remove",
                "Dry run",
                "is installed",
            ] {
                assert!(!text.contains(wrong), "{args:?}: {text}");
            }
        }
    }
    m.refuse(None);
    assert_eq!(m.names(), [OTHER]);
    assert!(m.status().contains("not installed"));
}

// ---- the programs ----

#[test]
fn s_alert_06_10_task_program_has_no_console_window() {
    let subsystem = |exe: &str| {
        let bytes = fs::read(exe).unwrap();
        let at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        // PE header, then 24 bytes, then `Subsystem` in the optional header.
        at(usize::from(at(0x3c)) + 24 + 68)
    };
    assert_eq!(
        subsystem(env!("CARGO_BIN_EXE_alert-monitor-task")),
        2,
        "GUI"
    );
    assert_eq!(subsystem(env!("CARGO_BIN_EXE_alert-monitor")), 3, "console");
}

#[test]
fn should_explain_the_schedule_commands_in_the_help() {
    for exe in [
        env!("CARGO_BIN_EXE_alert-monitor"),
        env!("CARGO_BIN_EXE_alert-monitor-task"),
    ] {
        for args in [&["--help"][..], &["schedule", "install", "--help"]] {
            let done = Command::new(exe).args(args).output().unwrap();
            assert_eq!(done.status.code(), Some(0));
            let help = String::from_utf8(done.stdout).unwrap();
            for word in [
                "schedule install",
                "schedule remove",
                "schedule status",
                "--every-minutes",
                "--dry-run",
                PROGRAM,
            ] {
                assert!(help.contains(word), "{word}: {help}");
            }
        }
    }
}

/// A machine that names no Task Scheduler has none, never the real one.
#[test]
fn should_never_reach_the_real_scheduler_by_default() {
    struct Bare;
    impl Outside for Bare {
        type Board = BoardJsonFile;
        type GitHub = FakeGitHub;
        fn clock(&self) -> Rc<dyn ClockPort> {
            Rc::new(At)
        }
        fn token(&self) -> Option<String> {
            None
        }
        fn board(&self, _: &Path, _: Rc<dyn ClockPort>) -> BoardJsonFile {
            unreachable!()
        }
        fn github(&self, _: &str, _: Option<String>) -> FakeGitHub {
            unreachable!()
        }
    }
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let args = ["schedule", "status"].map(OsString::from);
    assert_eq!(run(&args, &Bare, &mut out, &mut err), 2);
    let said = String::from_utf8(err).unwrap();
    assert!(said.contains("there is no Task Scheduler here"), "{said}");
}
