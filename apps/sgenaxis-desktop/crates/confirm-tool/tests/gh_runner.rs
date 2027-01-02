//! The one place that starts a program. What is started here is a program of its own that
//! stands in for `gh`: nothing connects anywhere, and there is no real credential.
#![cfg(windows)]
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::ports::PortError;
use eluslot_confirm_tool::gh_runner::{GhRunner, Limits, GH, LIMITS};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};
use std::{env, fs};

const TOKEN: &str = "fake-token-for-this-test";
static READ: [&str; 10] = [
    "api",
    "--method",
    "GET",
    "--hostname",
    "github.com",
    "--header",
    "Accept: application/vnd.github+json",
    "--header",
    "X-GitHub-Api-Version: 2022-11-28",
    "repos/example/repo/pulls/7",
];
/// Set for a process of this test program: the folder of the case it plays.
const CASE: &str = "ELUSLOT_TEST_GH_CASE";
/// Enough for the program to start on a busy machine. What hangs here does so for much
/// longer, so a call that comes back within this time has not waited for it.
const LONG: Duration = Duration::from_secs(100);

/// Of this process alone: other tests use the same folder for the builds at the same time.
fn own_folder() -> PathBuf {
    let all = Path::new(env!("CARGO_TARGET_TMPDIR")).join("confirm_tool_gh");
    all.join(std::process::id().to_string())
}

/// What processes of earlier days have left.
fn remove_old() {
    let day = Duration::from_secs(24 * 60 * 60);
    let all = own_folder();
    for old in fs::read_dir(all.parent().unwrap())
        .into_iter()
        .flatten()
        .flatten()
    {
        let changed = old.metadata().and_then(|data| data.modified());
        let is_old = changed.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > day));
        if is_old {
            let _ = fs::remove_dir_all(old.path());
        }
    }
}

/// The program that is started, built once.
fn fake() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        remove_old();
        let to = own_folder().join("program");
        fs::create_dir_all(&to).unwrap();
        let program = to.join("fake_gh.exe");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs/fake_gh.rs");
        let compiler = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let built = Command::new(compiler)
            .args(["--edition", "2021", "-D", "warnings", "-o"])
            .args([&program, &source])
            .status();
        assert!(built.unwrap().success());
        program
    })
}

/// A folder with the program and what it is to do.
struct Case(PathBuf);

impl Case {
    fn new(name: &str, plan: &str) -> Self {
        let folder = own_folder().join(name);
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        fs::create_dir_all(folder.join("work")).unwrap();
        // One file under many names: the system looks at a new one before it first runs.
        fs::hard_link(fake(), folder.join("gh.exe")).unwrap();
        fs::write(folder.join("plan"), plan).unwrap();
        Self(folder)
    }

    fn runner(&self, limits: Limits) -> GhRunner {
        GhRunner::new(self.0.join("gh.exe"), self.0.join("work"), limits).unwrap()
    }

    fn run_within(&self, time: Duration, bytes: usize) -> Result<CommandOutput, PortError> {
        self.start(Limits { time, bytes }, &READ).0
    }

    /// The answer, and how long it took from the start on.
    ///
    /// One start at a time: to let the program run, the runner looks through all threads of
    /// the system, and many starts at once in one process slow each other down by seconds.
    /// The next one has its turn when this program has written down that it runs, or when
    /// the call has ended without that. From then on they run side by side.
    fn start(
        &self,
        limits: Limits,
        args: &'static [&'static str],
    ) -> (Result<CommandOutput, PortError>, Duration) {
        static TURN: Mutex<()> = Mutex::new(());
        // A test that failed during its turn has given it back.
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let before = self.starts().len();
        let runner = self.runner(limits);
        let (send, answer) = channel();
        let since = Instant::now();
        // Not waited for if it never comes back, so that the test fails instead of hanging.
        thread::spawn(move || {
            let result = runner.run("gh", args, Some(&Secret::new(TOKEN)));
            let _ = send.send((result, since.elapsed()));
        });
        let most = limits.time + LONG;
        loop {
            match answer.recv_timeout(Duration::from_millis(5)) {
                Ok(answer) => return answer,
                Err(RecvTimeoutError::Disconnected) => panic!("the call has panicked"),
                Err(RecvTimeoutError::Timeout) if self.starts().len() > before => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let waited = since.elapsed();
            assert!(
                waited < most,
                "gh has neither started nor come back in {waited:?}"
            );
        }
        drop(turn);
        let answer = answer.recv_timeout(most);
        answer.expect("gh has started, but the call has not come back")
    }

    fn run(&self) -> Result<CommandOutput, PortError> {
        self.run_within(LONG, LIMITS.bytes)
    }

    /// What it was started with, once for each start.
    fn starts(&self) -> Vec<Vec<String>> {
        let starts = fs::read_to_string(self.0.join("starts")).unwrap_or_default();
        let args = |line: &str| line.split('\u{1f}').map(str::to_owned).collect();
        starts.lines().map(args).collect()
    }

    fn kept(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    /// Whether the last process that was left behind writes again. On a busy machine it may
    /// take a while until it has its turn.
    fn is_beating(&self) -> bool {
        let (before, since) = (self.kept("beat"), Instant::now());
        while since.elapsed() < LONG {
            sleep(Duration::from_millis(20));
            if before != self.kept("beat") {
                return true;
            }
        }
        false
    }

    /// Whether it has stopped for good: nothing new for some time, twice. What is ended may
    /// take a moment to be gone.
    fn has_stopped(&self) -> bool {
        let since = Instant::now();
        let mut same = 0;
        let mut before = self.kept("beat");
        while same < 2 && since.elapsed() < LONG {
            sleep(Duration::from_millis(800));
            let now = self.kept("beat");
            same = if now == before { same + 1 } else { 0 };
            before = now;
        }
        same == 2
    }

    fn left_in_work(&self) -> usize {
        fs::read_dir(self.0.join("work")).unwrap().count()
    }
}

fn ended(exit_code: i32, stdout: &str, stderr: &str) -> Result<CommandOutput, PortError> {
    Ok(CommandOutput {
        exit_code: Some(exit_code),
        stdout: stdout.into(),
        stderr: stderr.into(),
    })
}

/// It may have had an effect. The text says which way it went wrong, and nothing else.
fn unknown(result: Result<CommandOutput, PortError>) -> String {
    match result {
        Err(PortError::Unavailable(why)) => {
            assert!(!why.contains(TOKEN));
            why
        }
        other => panic!("{other:?}"),
    }
}

/// Ended when the test ends, whatever its result.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// This test program again, playing `part` with the case.
fn playing(part: &str, case: &Case) -> Command {
    let mut process = Command::new(env::current_exe().unwrap());
    process
        .args([part, "--exact", "--nocapture"])
        .env(CASE, &case.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    process
}

/// Otherwise one test that fails, or expects no start, would hold up all others.
#[test]
fn a_call_without_a_start_gives_its_turn_back() {
    let case = Case::new("turn", "out {}");
    fs::rename(case.0.join("gh.exe"), case.0.join("away.exe")).unwrap();
    let not_started = Err(PortError::Rejected("gh was not started".into()));
    assert_eq!(case.run(), not_started);
    // It fails while it has its turn: a folder that is not named in full is not taken.
    let failed = thread::spawn(|| Case("turn".into()).run()).join();
    assert!(failed.is_err());
    fs::rename(case.0.join("away.exe"), case.0.join("gh.exe")).unwrap();
    assert_eq!(case.run(), ended(0, "{}", ""));
}

// --- What is started -----------------------------------------------------------------------

#[test]
fn s_p3_01_30_only_listed_commands_are_started() {
    let case = Case::new("listed", "out {}");
    let runner = case.runner(LIMITS);
    let secret = Secret::new(TOKEN);
    let without = |at: usize| {
        let mut args = READ.to_vec();
        args.remove(at);
        args
    };
    let with = |more: &'static str| READ.iter().copied().chain([more]).collect::<Vec<_>>();
    let method = |name: &'static str| {
        let mut args = READ.to_vec();
        args[2] = name;
        args
    };
    for (program, args) in [
        ("gh", vec![]),
        ("gh", vec!["auth", "token"]),
        ("gh", vec!["pr", "merge", "7"]),
        ("gh", method("POST")),
        ("gh", method("PATCH")),
        ("gh", without(5)),
        ("gh", with("--body")),
        ("gh", with("")),
        ("gh", READ[..9].to_vec()),
        ("gh.exe", READ.to_vec()),
        ("GH", READ.to_vec()),
        ("", READ.to_vec()),
        ("cmd", vec!["/c", "exit"]),
        (GH, READ.to_vec()),
    ] {
        let result = runner.run(program, &args, Some(&secret));
        assert!(
            matches!(result, Err(PortError::Rejected(_))),
            "{program} {args:?}"
        );
    }
    assert_eq!(case.starts(), Vec::<Vec<String>>::new());
    assert_eq!(case.left_in_work(), 0);

    // One that is on the list is, just as it is, and once.
    assert_eq!(case.start(LIMITS, &READ).0, ended(0, "{}", ""));
    assert_eq!(case.starts(), [READ.to_vec()]);
}

#[test]
fn s_p3_01_30_program_is_named_in_full() {
    assert_eq!(GH, r"C:\Program Files\GitHub CLI\gh.exe");
    let case = Case::new("named", "");
    let work = case.0.join("work");
    for program in [
        "gh",
        "gh.exe",
        r".\gh.exe",
        r"\gh.exe",
        "C:gh.exe",
        "",
        // Would be run by a shell, or is not clear.
        r"C:\x\gh.cmd",
        r"C:\x\gh.bat",
        r"C:\x\gh",
    ] {
        let runner = GhRunner::new(program, &work, LIMITS);
        assert!(matches!(runner, Err(PortError::Rejected(_))), "{program}");
    }
    let runner = GhRunner::new(case.0.join("gh.exe"), "work", LIMITS);
    assert!(matches!(runner, Err(PortError::Rejected(_))));

    // Not there, or nowhere to run in: certainly not started.
    let secret = Secret::new(TOKEN);
    for (program, work, why) in [
        ("other.exe", "work", "gh was not started"),
        ("gh.exe", "other", "gh has no folder to run in"),
    ] {
        let runner = GhRunner::new(case.0.join(program), case.0.join(work), LIMITS).unwrap();
        let result = runner.run("gh", &READ, Some(&secret));
        assert_eq!(result, Err(PortError::Rejected(why.into())));
    }
    assert!(case.starts().is_empty());
    assert_eq!(case.left_in_work(), 0);
}

// --- What it is given ----------------------------------------------------------------------

/// Not a test of its own: runs the command in a process whose settings are known.
#[test]
fn run_in_this_process() {
    if let Some(folder) = env::var_os(CASE) {
        let _ = Case(folder.into()).run_within(LONG, 1000);
    }
}

#[test]
fn s_p3_01_30_only_its_own_settings() {
    let case = Case::new("settings", "token");
    // Another `gh` where a search would find one.
    let other = Case::new("settings_other", "");
    let status = playing("run_in_this_process", &case)
        .current_dir(&other.0)
        .env("PATH", &other.0)
        .env("GH_TOKEN", "of-the-user")
        .env("GITHUB_TOKEN", "of-the-user")
        .env("GH_ENTERPRISE_TOKEN", "of-the-user")
        .env("GH_HOST", "example.com")
        .env("GH_REPO", "example/other")
        .env("GH_CONFIG_DIR", &other.0)
        .env("GH_DEBUG", "api")
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("APPDATA", &other.0)
        .status();
    assert!(status.unwrap().success());
    assert!(other.starts().is_empty());
    assert_eq!(case.starts(), [READ.to_vec()]);

    let here = case.kept("here");
    let (here, files) = here.split_once('\n').unwrap();
    let work = case.0.join("work");
    assert_eq!(Path::new(here).parent(), Some(&*work));
    assert_eq!(files, "0");
    let mut expected = vec![
        r"SystemRoot=C:\Windows".to_owned(),
        "GH_PROMPT_DISABLED=1".into(),
        "GH_NO_UPDATE_NOTIFIER=1".into(),
        "GH_NO_EXTENSION_UPDATE_NOTIFIER=1".into(),
        "GH_TELEMETRY=false".into(),
        "DO_NOT_TRACK=1".into(),
        "NO_COLOR=1".into(),
        format!("GH_TOKEN={TOKEN}"),
    ];
    for name in [
        "GH_CONFIG_DIR",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
    ] {
        expected.push(format!("{name}={}", here.replace('/', r"\")));
    }
    expected.sort();
    let given = case.kept("settings").replace('/', r"\");
    assert_eq!(given.lines().collect::<Vec<_>>(), expected);
    // What it kept there is gone.
    assert_eq!(case.left_in_work(), 0);
}

#[test]
fn s_p3_01_30_each_run_has_its_own_folder() {
    let case = Case::new("folders", "");
    let mut seen = Vec::new();
    for _ in 0..3 {
        case.run().unwrap();
        let here = case.kept("here");
        assert!(here.ends_with("\n0") && !seen.contains(&here), "{here}");
        seen.push(here);
    }
    assert_eq!(case.left_in_work(), 0);
    // One that is still there, from a process that was cut off, is not used.
    let old = |number: usize| {
        let folder = format!("work/gh-{}-{number}", std::process::id());
        case.0.join(folder)
    };
    for number in 0..500 {
        fs::create_dir(old(number)).unwrap();
        fs::write(old(number).join("config.yml"), "old").unwrap();
    }
    case.run().unwrap();
    assert!(case.kept("here").ends_with("\n0"));
    for number in 0..500 {
        let kept = fs::read_to_string(old(number).join("config.yml"));
        assert_eq!(kept.unwrap(), "old");
    }
}

#[test]
fn s_p3_01_30_credential_only_in_the_environment() {
    let case = Case::new("credential", "token\nexit 1");
    let result = case.run();
    // Even a program that prints it does not bring it back.
    assert_eq!(result, ended(1, "<[credential]>", "[[credential]]"));
    assert!(case.kept("settings").contains(&format!("GH_TOKEN={TOKEN}")));
    assert!(!format!("{:?}", case.starts()).contains(TOKEN));

    // Without one it might take a login that the system keeps for the user, so it is not
    // started. Nor with one that cannot be handed over, which the error does not repeat.
    let case = Case::new("no_credential", "");
    let runner = case.runner(LIMITS);
    let (empty, bad) = (Secret::new(""), Secret::new(format!("{TOKEN}\0")));
    for (credential, why) in [
        (None, "gh is not started without a credential"),
        (Some(&empty), "gh is not started without a credential"),
        (Some(&bad), "gh was not started"),
    ] {
        let result = runner.run("gh", &READ, credential);
        assert_eq!(result, Err(PortError::Rejected(why.into())));
    }
    assert!(case.starts().is_empty());
    assert_eq!(case.left_in_work(), 0);
}

// --- How it ends ---------------------------------------------------------------------------

#[test]
fn s_p3_01_30_a_failure_is_an_answer() {
    for code in [0, 1, 4, 259] {
        let case = Case::new(
            &format!("exit_{code}"),
            &format!("out o\nerr e\nexit {code}"),
        );
        assert_eq!(case.run(), ended(code, "o", "e"));
        assert_eq!(case.starts().len(), 1);
    }
}

#[test]
fn s_p3_01_30_answers_as_large_as_two_trees() {
    const TREE: usize = 2_500_000;
    let case = Case::new(
        "large",
        &format!("many {}\nmany-err {TREE}\nout z", 2 * TREE),
    );
    let output = case.run().unwrap();
    assert_eq!(output.stdout.len(), 2 * TREE + 1);
    assert!(output.stdout.ends_with("az"));
    assert_eq!(output.stderr.len(), TREE);
}

#[test]
fn s_p3_01_30_a_part_of_an_answer_is_none() {
    for (what, size, is_whole) in [
        ("many", 99_999, true),
        ("many", 100_000, true),
        ("many", 100_001, false),
        ("many", 3_000_000, false),
        ("many-err", 100_000, true),
        ("many-err", 100_001, false),
    ] {
        let case = Case::new(&format!("part_{what}_{size}"), &format!("{what} {size}"));
        let result = case.run_within(LONG, 100_000);
        if is_whole {
            let output = result.unwrap();
            assert_eq!(output.stdout.len() + output.stderr.len(), size);
        } else {
            assert_eq!(unknown(result), "the answer of gh is too long");
        }
        assert_eq!(case.starts().len(), 1);
    }
    // It is not waited for after that.
    let case = Case::new("part_hangs", "many 200000\nhang");
    let limits = Limits {
        time: LONG,
        bytes: 100_000,
    };
    let (result, took) = case.start(limits, &READ);
    assert_eq!(unknown(result), "the answer of gh is too long");
    assert!(took < LONG);

    let case = Case::new("part_no_text", "no-text");
    assert_eq!(unknown(case.run()), "the answer of gh is not text");
}

/// The time that it gets has to be enough for the program to do all before it hangs. If it
/// was not, on a busy machine, that says nothing, and it is done again with more.
fn is_ended_in_time(name: &str, plan: &str) -> Case {
    for seconds in [5, 20, 80] {
        let case = Case::new(&format!("{name}_{seconds}"), plan);
        let time = Duration::from_secs(seconds);
        let (result, took) = case.start(Limits { time, bytes: 1000 }, &READ);
        assert!(took < time + LONG, "{took:?}");
        // Whatever it had done by then.
        assert_eq!(case.left_in_work(), 0);
        if !case.0.join("done").exists() {
            assert!(result.is_err());
            continue;
        }
        assert_eq!(unknown(result), "gh did not end in time");
        assert!(took >= time, "{took:?}");
        assert_eq!(case.starts().len(), 1);
        return case;
    }
    panic!("the program never had enough time");
}

#[test]
fn s_p3_01_30_ended_in_time() {
    is_ended_in_time("hangs", "out {}\nhang");
}

#[test]
fn s_p3_01_30_ended_in_time_after_its_answer() {
    is_ended_in_time("hangs_closed", "out {}\ncloses\nhang");
}

/// The process between them is gone by then.
#[test]
fn s_p3_01_30_ended_in_time_with_all_it_started() {
    let case = is_ended_in_time("hangs_silent", "out {}\nleaves silent\nhang");
    assert!(case.has_stopped());
}

/// It ended itself, but what it left behind could still write.
#[test]
fn s_p3_01_30_an_answer_that_stays_open_is_none() {
    let case = is_ended_in_time("ended_open", "out {}\nleaves open");
    assert!(case.has_stopped());
}

#[test]
fn s_p3_01_30_nothing_stays_behind_a_good_answer() {
    let case = Case::new("ended_silent", "out {}\nleaves silent");
    assert_eq!(case.run(), ended(0, "{}", ""));
    assert!(case.has_stopped());
}

/// At its very first step it is in a job, and this process is not in there.
#[test]
fn s_p3_01_30_in_a_job_before_it_runs() {
    let case = Case::new("job", "");
    case.run().unwrap();
    let job = case.kept("job");
    let of_the_job: Vec<&str> = job.trim_matches(['[', ']']).split(", ").collect();
    assert_ne!(of_the_job, [""]);
    assert!(!of_the_job.contains(&&*std::process::id().to_string()));
}

#[test]
fn s_p3_01_30_ends_with_the_tool() {
    let case = Case::new("engine", "leaves silent\nhang");
    let mut engine = Process(playing("run_in_this_process", &case).spawn().unwrap());
    let since = Instant::now();
    while !case.0.join("beat").exists() {
        assert!(since.elapsed() < LONG);
        sleep(Duration::from_millis(20));
    }
    assert!(case.is_beating());
    engine.0.kill().unwrap();
    engine.0.wait().unwrap();
    assert!(case.has_stopped());
}
