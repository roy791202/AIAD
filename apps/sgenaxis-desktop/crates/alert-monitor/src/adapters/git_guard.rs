//! Is the working folder fit to be judged (PD-ALERT-BOARD-GUARD-01)? This is the only
//! place that starts `git`, and only with the commands in [`is_allowed`].
//!
//! Nothing here changes the Owner's work: the one command that writes moves
//! `refs/remotes/origin/main`. Settings of the repository that would start other
//! programs are overridden on the command line, which wins over every file,
//! included ones too.
use crate::adapters::process_tree::{self, ProcessTree};
use crate::ports::{BoardWritePort, CommitReport, FixCardSpec, PortError, WritableLight};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(30);
const MAIN: &str = "refs/heads/main";
pub(crate) const REMOTE_MAIN: &str = "refs/remotes/origin/main";
pub(crate) const BOARD: &str = "docs/board.json";

/// Without the empty `--refmap` it would also move whatever
/// refs the Owner's `remote.origin.fetch` names.
const FETCH_MAIN: [&str; 8] = [
    "fetch",
    "--refmap=",
    "--no-tags",
    "--no-write-fetch-head",
    "--no-recurse-submodules",
    "--no-auto-maintenance",
    "origin",
    "+refs/heads/main:refs/remotes/origin/main",
];

/// Brings the branches of GitHub to a place of the monitor's own. `--prune` removes
/// from there what is gone on GitHub; no other ref moves.
pub(crate) const FETCH_BRANCHES: [&str; 9] = [
    "fetch",
    "--refmap=",
    "--prune",
    "--no-tags",
    "--no-write-fetch-head",
    "--no-recurse-submodules",
    "--no-auto-maintenance",
    "origin",
    "+refs/heads/*:refs/alert-monitor/heads/*",
];
pub(crate) const LOCAL_BRANCHES: &str = "refs/heads";
pub(crate) const GITHUB_BRANCHES: &str = "refs/alert-monitor/heads";
pub(crate) const NOT_IN_MAIN: &str = "--no-merged=refs/remotes/origin/main";
pub(crate) const IN_MAIN: &str = "--merged=refs/remotes/origin/main";
/// Other formats could have signatures checked, by a program the repository names.
pub(crate) const BRANCH_FORMAT: &str = "--format=%(objectname)|%(committerdate:unix)|%(refname)";

/// Set for every call.
const SETTINGS: [&str; 7] = [
    "core.fsmonitor=false",
    "core.hooksPath=/dev/null",
    // Asked for the refs of borrowed object folders; `true` answers "none".
    "core.alternateRefsCommand=true",
    "protocol.ext.allow=never",
    // `reflog show` would check signatures, with a program the repository names.
    "log.showSignature=false",
    // A fetch may otherwise also write one.
    "fetch.writeCommitGraph=false",
    // `git_branches.rs` reads which branches a fetch names.
    "fetch.output=full",
];

/// The `GIT_*` variables git still gets: how to reach a server, not which
/// repository, settings or programs to use.
const KEPT_GIT_VARS: [&str; 5] = [
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_SSH_VARIANT",
    "GIT_SSL_CAINFO",
    "GIT_SSL_CAPATH",
];

/// Whether git may be started with `args`. Commands that only read are listed with
/// the options that keep them so: `symbolic-ref HEAD <ref>` would switch branches.
pub fn is_allowed(args: &[&str]) -> bool {
    let name = |a: &&str| !a.is_empty() && !a.starts_with('-');
    match args {
        ["fetch", ..] => args == FETCH_MAIN || args == FETCH_BRANCHES,
        ["for-each-ref", which, format, refs] => {
            [NOT_IN_MAIN, IN_MAIN].contains(which)
                && *format == BRANCH_FORMAT
                && [LOCAL_BRANCHES, GITHUB_BRANCHES].contains(refs)
        }
        ["reflog", "show", "-n", "1", "--date=unix", "--format=%gd", branch] => {
            branch.starts_with("refs/heads/")
        }
        ["rev-parse", "--show-toplevel"] | ["symbolic-ref", "-q", "HEAD"] => true,
        ["rev-parse", "--verify", "-q", object] => name(object),
        ["rev-parse", rest @ ..] => {
            !rest.is_empty()
                && rest.len() % 2 == 0
                && rest.chunks(2).all(|p| p[0] == "--git-path" && name(&p[1]))
        }
        ["merge-base", "--is-ancestor", a, b] => name(a) && name(b),
        ["cat-file", "-e" | "-t" | "-s" | "blob", object] => name(object),
        ["diff", "--cached", "--quiet"] => true,
        ["diff", "--cached", "--quiet", "--", paths @ ..] => !paths.is_empty(),
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitError {
    NotAllowed,
    /// No `git` outside the project folder.
    NotFound,
    NotStarted(ErrorKind),
    TimedOut,
}

/// A finished call. `code` is `None` if git was ended from outside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// `git` for one project folder.
#[derive(Debug, Clone)]
pub struct Git {
    root: PathBuf,
    limit: Duration,
}

impl Git {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            limit: LIMIT,
        }
    }

    /// Wait at most `limit` for each call.
    pub fn within(mut self, limit: Duration) -> Self {
        self.limit = limit.min(LIMIT);
        self
    }

    pub fn run(&self, args: &[&str]) -> Result<Done, GitError> {
        if !is_allowed(args) {
            return Err(GitError::NotAllowed);
        }
        // Folders of the project, and relative ones such as `.`, are no place to
        // look for programs, neither for this program nor for git itself.
        let real_root = fs::canonicalize(&self.root).unwrap_or_else(|_| self.root.clone());
        let folders: Vec<PathBuf> = env::var_os("PATH")
            .map(|path| env::split_paths(&path).collect())
            .unwrap_or_default();
        let safe = |p: &Path| fs::canonicalize(p).is_ok_and(|real| !real.starts_with(&real_root));
        let folders: Vec<PathBuf> = folders
            .into_iter()
            .filter(|f| f.is_absolute() && safe(f))
            .collect();
        let name = if cfg!(windows) { "git.exe" } else { "git" };
        let program = folders
            .iter()
            .map(|f| f.join(name))
            .find(|p| p.is_file() && safe(p))
            .ok_or(GitError::NotFound)?;
        let mut cmd = Command::new(program);
        for (key, _) in env::vars_os() {
            if is_withheld(&key) {
                cmd.env_remove(key);
            }
        }
        cmd.env("PATH", env::join_paths(folders).unwrap_or_default())
            .env("LC_ALL", "C")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            // What `git replace` shows instead is not what is on GitHub.
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            // Nobody is there to answer.
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("GCM_INTERACTIVE", "never")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .arg("--no-pager")
            .arg("-C")
            .arg(&self.root);
        for setting in SETTINGS {
            cmd.args(["-c", setting]);
        }
        let (first, rest) = args.split_at(1);
        cmd.args(first);
        match first {
            ["diff"] => {
                cmd.args(["--no-ext-diff", "--no-textconv"]);
            }
            // The usual program. The setting of that name cannot be overridden: of
            // several values git takes the first.
            ["fetch"] => {
                cmd.arg("--upload-pack=git-upload-pack");
            }
            _ => {}
        }
        cmd.args(rest);
        run_bounded(cmd, self.limit)
    }
}

/// Variables git must not see: those of the monitor, which hold secrets, and those
/// that would point git elsewhere.
fn is_withheld(key: &OsStr) -> bool {
    let key = key.to_string_lossy().to_ascii_uppercase();
    key.starts_with("ALERT_MONITOR_")
        || key.starts_with("GIT_") && !KEPT_GIT_VARS.contains(&key.as_str())
}

/// The limit covers the process and both pipes; at the limit everything git started
/// is ended with it. (`github.rs` has the same for `gh` and is not to be changed.)
fn run_bounded(mut cmd: Command, limit: Duration) -> Result<Done, GitError> {
    let deadline = Instant::now() + limit;
    watch(start(&mut cmd)?, deadline)
}

fn start(cmd: &mut Command) -> Result<Child, GitError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process_tree::prepare(cmd);
    cmd.spawn().map_err(|e| GitError::NotStarted(e.kind()))
}

fn watch(mut child: Child, deadline: Instant) -> Result<Done, GitError> {
    let tree = match ProcessTree::adopt(&child) {
        Ok(tree) => Some(tree),
        // A program that has ended cannot be taken charge of, and need not be.
        Err(_) if ends_within(&mut child, Duration::from_secs(1)) => None,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(GitError::NotStarted(e.kind()));
        }
    };
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let (mut status, mut out, mut err) = (None, None, None);
    loop {
        if status.is_none() {
            status = child.try_wait().unwrap_or(None);
        }
        out = out.or_else(|| stdout.try_recv().ok());
        err = err.or_else(|| stderr.try_recv().ok());
        if let (Some(status), Some(out), Some(err)) = (status, &out, &err) {
            return Ok(Done {
                code: status.code(),
                out: String::from_utf8_lossy(out).into_owned(),
                err: String::from_utf8_lossy(err).into_owned(),
            });
        }
        if Instant::now() >= deadline {
            if let Some(tree) = &tree {
                tree.kill();
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(GitError::TimedOut);
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Whether `child` has ended, or does so within `limit`.
fn ends_within(child: &mut Child, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => return false,
        }
    }
}

/// Read a pipe on its own thread so a chatty child never blocks on a full one.
fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = send.send(bytes);
    });
    receive
}

/// Why nothing may be judged or written. Fixed text only: what git says may hold
/// an address with a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stop {
    pub code: u8,
    pub reason: &'static str,
    /// What the Owner can do about it.
    pub advice: &'static str,
}

const FAILED: u8 = 2;
/// The folder is not a plain copy of `main`; the Owner has to act.
const UNFIT: u8 = 5;
/// The board is not the one of `main`.
const OUT_OF_DATE: u8 = 6;

const fn stop(code: u8, reason: &'static str, advice: &'static str) -> Stop {
    Stop {
        code,
        reason,
        advice,
    }
}

const NOT_TOP: Stop = stop(
    UNFIT,
    "the project folder is not the top of a git working folder",
    "Give the top folder of the main working folder with --root.",
);
const NOT_TRUSTED: Stop = stop(
    UNFIT,
    "git does not trust the project folder, because it belongs to another user",
    "Run git status there and follow what it says about safe.directory.",
);
const MERGING: Stop = stop(
    UNFIT,
    "a merge is not finished",
    "Finish it, or undo it with git merge --abort.",
);
const REBASING: Stop = stop(
    UNFIT,
    "a rebase is not finished",
    "Finish it, or undo it with git rebase --abort.",
);
const PICKING: Stop = stop(
    UNFIT,
    "a cherry-pick is not finished",
    "Finish it, or undo it with git cherry-pick --abort.",
);
const REVERTING: Stop = stop(
    UNFIT,
    "a revert is not finished",
    "Finish it, or undo it with git revert --abort.",
);
const SEQUENCE: Stop = stop(
    UNFIT,
    "a cherry-pick or revert of several commits is not finished",
    "Run git status there and finish or undo it.",
);
const DETACHED: Stop = stop(
    UNFIT,
    "no branch is checked out",
    "Run git switch main in the project folder.",
);
const OTHER_BRANCH: Stop = stop(
    UNFIT,
    "another branch than main is checked out",
    "Run git switch main in the project folder.",
);
const NO_COMMIT: Stop = stop(
    UNFIT,
    "main has no commit yet",
    "Give the main working folder of the project with --root.",
);
const NOT_PUSHED: Stop = stop(
    UNFIT,
    "main has a commit that is not on GitHub",
    "See git log origin/main..main, and move those commits to another branch or push them.",
);
const MOVED: Stop = stop(
    UNFIT,
    "the branch or the last commit changed during the check",
    "Nothing was written. The next run checks again.",
);
const OLD_BOARD: Stop = stop(
    OUT_OF_DATE,
    "the board is out of date: main on GitHub has a different one",
    "Run git pull --ff-only in the project folder.",
);
const NO_BOARD: Stop = stop(
    FAILED,
    "docs/board.json is not in the last commit of main",
    "Check that --root is the folder of the right project.",
);
const NO_GIT: Stop = stop(
    FAILED,
    "git could not be found or started",
    "Install git, or add its folder to PATH.",
);
const NO_ANSWER: Stop = stop(
    FAILED,
    "git could not tell the state of the project folder",
    "Run git status there to see why. The next run tries again.",
);
const NOT_FETCHED: Stop = stop(
    FAILED,
    "main on GitHub could not be read, so it cannot be told whether the board is current",
    "Run git fetch origin in the project folder to see why. The next run tries again.",
);
const FETCH_TIMED_OUT: Stop = stop(
    FAILED,
    "main on GitHub did not answer in time, so it cannot be told whether the board is current",
    "Check the network. The next run tries again.",
);

fn failed(e: GitError) -> Stop {
    match e {
        GitError::NotFound | GitError::NotStarted(_) => NO_GIT,
        GitError::NotAllowed | GitError::TimedOut => NO_ANSWER,
    }
}

/// Files that exist while something is unfinished, the more telling ones first.
const UNFINISHED: [(&str, Stop); 6] = [
    ("rebase-merge", REBASING),
    ("rebase-apply", REBASING),
    ("MERGE_HEAD", MERGING),
    ("CHERRY_PICK_HEAD", PICKING),
    ("REVERT_HEAD", REVERTING),
    ("sequencer", SEQUENCE),
];

/// Git's refusal to name the top folder.
fn no_top(err: &str) -> Stop {
    if err.contains("dubious ownership") {
        NOT_TRUSTED
    } else if err.contains("not a git repository") || err.contains("must be run in a work tree") {
        NOT_TOP
    } else {
        NO_ANSWER
    }
}

impl Git {
    /// The id of `object`; `None` if there is no such object.
    fn id(&self, object: &str) -> Result<Option<String>, Stop> {
        let done = self
            .run(&["rev-parse", "--verify", "-q", object])
            .map_err(failed)?;
        match done.code {
            Some(0) => Ok(Some(done.out.trim().to_string())),
            Some(1) => Ok(None),
            _ => Err(NO_ANSWER),
        }
    }

    /// The last commit, if the folder is the top of a git working folder with `main`
    /// checked out and nothing unfinished.
    fn plain_main(&self) -> Result<String, Stop> {
        let top = self
            .run(&["rev-parse", "--show-toplevel"])
            .map_err(failed)?;
        if top.code != Some(0) {
            return Err(no_top(&top.err));
        }
        let real = |p: &Path| fs::canonicalize(p).ok();
        let top = real(Path::new(top.out.trim_end_matches(['\r', '\n'])));
        if top.is_none() || top != real(&self.root) {
            return Err(NOT_TOP);
        }
        let mut ask = vec!["rev-parse"];
        for (file, _) in UNFINISHED {
            ask.extend(["--git-path", file]);
        }
        let paths = self.run(&ask).map_err(failed)?;
        if paths.code != Some(0) || paths.out.lines().count() != UNFINISHED.len() {
            return Err(NO_ANSWER);
        }
        for (path, (_, unfinished)) in paths.out.lines().zip(UNFINISHED) {
            if self.root.join(path).exists() {
                return Err(unfinished);
            }
        }
        let branch = self.run(&["symbolic-ref", "-q", "HEAD"]).map_err(failed)?;
        match branch.code {
            Some(0) if branch.out.trim() == MAIN => {}
            Some(0) => return Err(OTHER_BRANCH),
            Some(1) => return Err(DETACHED),
            _ => return Err(NO_ANSWER),
        }
        self.id("HEAD^{commit}")?.ok_or(NO_COMMIT)
    }

    /// Whether the board may be judged; returns the last commit it was checked at.
    pub fn check(&self) -> Result<String, Stop> {
        let head = self.plain_main()?;
        match self.run(&FETCH_MAIN) {
            Ok(done) if done.code == Some(0) => {}
            Ok(_) => return Err(NOT_FETCHED),
            Err(GitError::TimedOut) => return Err(FETCH_TIMED_OUT),
            Err(e) => return Err(failed(e)),
        }
        let remote = self
            .id(&format!("{REMOTE_MAIN}^{{commit}}"))?
            .ok_or(NOT_FETCHED)?;
        let behind = self
            .run(&["merge-base", "--is-ancestor", &head, &remote])
            .map_err(failed)?;
        match behind.code {
            Some(0) => {}
            Some(1) => return Err(NOT_PUSHED),
            _ => return Err(NO_ANSWER),
        }
        let board = |commit: &str| self.id(&format!("{commit}:{BOARD}"));
        match (board(&head)?, board(&remote)?) {
            (None, None) => Err(NO_BOARD),
            (here, there) if here != there => Err(OLD_BOARD),
            _ => Ok(head),
        }
    }

    /// Whether the folder is still as [`Self::check`] found it.
    fn is_still_at(&self, head: &str) -> Result<(), Stop> {
        match self.plain_main() {
            Ok(now) if now == head => Ok(()),
            Ok(_) | Err(OTHER_BRANCH | DETACHED | NO_COMMIT) => Err(MOVED),
            Err(why) => Err(why),
        }
    }
}

/// Looks at the folder again right before `W` writes, and stops it if the branch or
/// the last commit is no longer the one that was checked.
pub struct GuardedWrite<'a, W> {
    inner: W,
    git: &'a Git,
    head: String,
    /// Set when a write was stopped.
    pub stopped: Option<Stop>,
    /// Whether `W` itself failed to write.
    pub write_failed: bool,
}

impl<'a, W> GuardedWrite<'a, W> {
    /// `head` is what [`Git::check`] returned.
    pub fn new(inner: W, git: &'a Git, head: String) -> Self {
        Self {
            inner,
            git,
            head,
            stopped: None,
            write_failed: false,
        }
    }
}

/// Only `commit` writes; the others prepare what it writes.
impl<W: BoardWritePort> BoardWritePort for GuardedWrite<'_, W> {
    fn set_light(
        &mut self,
        card_id: &str,
        light: WritableLight,
        reason: &str,
    ) -> Result<(), PortError> {
        self.inner.set_light(card_id, light, reason)
    }

    fn append_note(&mut self, card_id: &str, text: &str) -> Result<(), PortError> {
        self.inner.append_note(card_id, text)
    }

    fn append_history(&mut self, card_id: &str, note: &str) -> Result<(), PortError> {
        self.inner.append_history(card_id, note)
    }

    fn create_fix_card(&mut self, fix: &FixCardSpec) -> Result<String, PortError> {
        self.inner.create_fix_card(fix)
    }

    fn commit(&mut self) -> CommitReport {
        if let Err(why) = self.git.is_still_at(&self.head) {
            self.stopped = Some(why);
            return CommitReport {
                failure: Some(PortError::Unavailable(why.reason.into())),
                ..CommitReport::default()
            };
        }
        let report = self.inner.commit();
        self.write_failed = report.failure.is_some();
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_tell_apart_why_git_names_no_top_folder() {
        let dubious = "fatal: detected dubious ownership in repository at 'D:/x'\n";
        assert_eq!(no_top(dubious), NOT_TRUSTED);
        let none = "fatal: not a git repository (or any of the parent directories): .git\n";
        assert_eq!(no_top(none), NOT_TOP);
        let bare = "fatal: this operation must be run in a work tree\n";
        assert_eq!(no_top(bare), NOT_TOP);
        assert_eq!(no_top("fatal: bad config line 1"), NO_ANSWER);
    }

    /// `cmd /c line`, started the way git is.
    #[cfg(windows)]
    fn started(line: &str) -> Child {
        start(Command::new("cmd").args(["/c", line])).unwrap()
    }

    /// A fast git can be done before it is taken charge of (T21 acceptance).
    #[cfg(windows)]
    #[test]
    fn should_report_the_result_of_a_program_that_ended_at_once() {
        let mut child = started("echo out& echo err>&2& exit 3");
        while child.try_wait().unwrap().is_none() {
            thread::sleep(Duration::from_millis(5));
        }
        let done = watch(child, Instant::now() + LIMIT).expect("its result");
        assert_eq!(done.code, Some(3));
        assert_eq!((done.out.trim(), done.err.trim()), ("out", "err"));
    }

    /// `ping` keeps the file open; Windows refuses to delete it until `ping` is gone.
    #[cfg(windows)]
    #[test]
    fn should_end_what_git_started_when_the_time_is_up() {
        let held = env::temp_dir().join(format!("alert-guard-held-{}", std::process::id()));
        let child = start(
            Command::new("cmd")
                .args(["/c", "ping -n 60 127.0.0.1 > %HELD%"])
                .env("HELD", &held),
        )
        .unwrap();
        let done = watch(child, Instant::now() + Duration::from_secs(3));
        assert_eq!(done, Err(GitError::TimedOut));
        assert!(held.exists(), "ping was started");
        let deadline = Instant::now() + Duration::from_secs(10);
        while fs::remove_file(&held).is_err() {
            assert!(Instant::now() < deadline, "ping is still running");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn should_withhold_what_points_git_elsewhere_and_every_monitor_variable() {
        for key in [
            "GIT_DIR",
            "Git_Work_Tree",
            "GIT_INDEX_FILE",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_PARAMETERS",
            "GIT_EXEC_PATH",
            "GIT_TRACE",
            "ALERT_MONITOR_GH_TOKEN",
            "alert_monitor_telegram_token",
        ] {
            assert!(is_withheld(OsStr::new(key)), "{key}");
        }
        for key in ["PATH", "HOME", "GIT_SSH_COMMAND", "GITHUB_TOKEN"] {
            assert!(!is_withheld(OsStr::new(key)), "{key}");
        }
    }
}
