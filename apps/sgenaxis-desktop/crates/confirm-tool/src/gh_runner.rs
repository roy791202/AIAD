//! The one place that starts a program: `gh`, for the commands on the list of this
//! tool and for nothing else. No other file here may start one.
//!
//! - The list is asked here, right before the start.
//! - The program is named by its full path. Nothing is searched for, and no shell is used.
//! - It gets the few settings below and nothing from the environment of this process. It
//!   runs in an empty folder of its own, which it also takes for the one of its settings.
//! - The credential is given to it in its environment alone, and without one it is not
//!   started. It is taken out of what the program prints, and errors are fixed texts.
//! - It is in a job of Windows before its first instruction. Whatever it starts is in there
//!   too, and all of it ends with the call, or with this process.
//! - One call is one start: nothing is tried again.
//!
//! `Rejected` is said only if no instruction of it was run. Everything else without a whole
//! answer is `Unavailable`.
//!
//! The engine has one like it for its own list. The two are kept apart, so that neither
//! list can be changed through the other program.
//!
//! On other systems there is no such protection yet, so there nothing is started.
use crate::commands::is_allowed;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::ports::PortError;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the installer of `gh` puts it.
pub const GH: &str = r"C:\Program Files\GitHub CLI\gh.exe";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// From the start to the end of the whole answer.
    pub time: Duration,
    /// For the output and for the errors, each. More is no answer, not a part of one.
    pub bytes: usize,
}

/// The largest answer is the list of all files of a repository: 2.5 MB for ours, and the
/// platform ends it at about 7 MB.
pub const LIMITS: Limits = Limits {
    time: Duration::from_secs(60),
    bytes: 16 * 1024 * 1024,
};

#[cfg_attr(not(windows), allow(dead_code))]
pub struct GhRunner {
    program: PathBuf,
    work: PathBuf,
    limits: Limits,
}

impl GhRunner {
    /// `work` is an existing folder, in which each call makes and removes one of its own.
    pub fn new(
        program: impl Into<PathBuf>,
        work: impl Into<PathBuf>,
        limits: Limits,
    ) -> Result<Self, PortError> {
        let (program, work) = (program.into(), work.into());
        // Windows would hand a script to a shell.
        let is_program = !cfg!(windows) || program.extension().is_some_and(|e| e == "exe");
        if !is_program || !is_full(&program) || !is_full(&work) {
            return Err(rejected("gh is not named by its full path"));
        }
        Ok(Self {
            program,
            work,
            limits,
        })
    }
}

impl CommandRunner for GhRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        credential: Option<&Secret>,
    ) -> Result<CommandOutput, PortError> {
        if !is_allowed(program, args) {
            return Err(rejected("not a command on the list"));
        }
        start(self, args, credential)
    }
}

fn is_full(path: &Path) -> bool {
    path.is_absolute()
}

fn rejected(why: &str) -> PortError {
    PortError::Rejected(why.to_owned())
}

#[cfg(not(windows))]
fn start(_: &GhRunner, _: &[&str], _: Option<&Secret>) -> Result<CommandOutput, PortError> {
    Err(rejected("starting gh is not supported on this system"))
}

#[cfg(windows)]
use on_windows::start;

#[cfg(windows)]
#[allow(unsafe_code)]
mod on_windows {
    use super::{rejected, CommandOutput, GhRunner, PortError, Secret};
    use std::fs;
    use std::io::{ErrorKind, Read};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{channel, Sender};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{
        OpenThread, ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME,
    };

    /// All that it is told, besides its folder and the credential: where Windows is, and to
    /// ask, look for and report nothing on its own.
    const SETTINGS: [(&str, &str); 7] = [
        ("SystemRoot", r"C:\Windows"),
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
        ("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1"),
        ("GH_TELEMETRY", "false"),
        ("DO_NOT_TRACK", "1"),
        ("NO_COLOR", "1"),
    ];
    /// Where it would look for settings and a login, or leave something: its own folder.
    const FOLDERS: [&str; 6] = [
        "GH_CONFIG_DIR",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
    ];

    pub(super) fn start(
        runner: &GhRunner,
        args: &[&str],
        credential: Option<&Secret>,
    ) -> Result<CommandOutput, PortError> {
        // `gh` alone would look for a login that the system keeps for the user.
        let token = credential.map_or("", Secret::reveal);
        if token.is_empty() {
            return Err(rejected("gh is not started without a credential"));
        }
        let deadline = Instant::now() + runner.limits.time;
        // Dropped in the other order: first the program ends, then its folder goes.
        let folder = Folder::new(&runner.work)?;
        let mut command = Command::new(&runner.program);
        command
            .args(args)
            .current_dir(&folder.0)
            .env_clear()
            .envs(SETTINGS)
            .env("GH_TOKEN", token)
            .envs(FOLDERS.map(|name| (name, &folder.0)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut started = Started::new(command)?;
        let (exit_code, output) = started.wait(deadline, runner.limits.bytes)?;
        let text = |bytes: Vec<u8>| match String::from_utf8(bytes) {
            Ok(text) => Ok(text.replace(token, "[credential]")),
            Err(_) => Err(unclear("the answer of gh is not text")),
        };
        let [stdout, stderr] = output;
        Ok(CommandOutput {
            exit_code,
            stdout: text(stdout)?,
            stderr: text(stderr)?,
        })
    }

    fn unclear(why: &str) -> PortError {
        PortError::Unavailable(why.to_owned())
    }

    /// Empty when it is made, and removed afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(work: &Path) -> Result<Self, PortError> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            loop {
                let number = NEXT.fetch_add(1, Ordering::Relaxed);
                let folder = work.join(format!("gh-{}-{number}", std::process::id()));
                match fs::create_dir(&folder) {
                    Ok(()) => return Ok(Self(folder)),
                    // Left by an earlier process that was cut off.
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                    Err(_) => return Err(rejected("gh has no folder to run in")),
                }
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            // What was ended may keep it busy for a moment. No credential is ever in there,
            // so one that stays does no harm.
            for _ in 0..500 {
                if fs::remove_dir_all(&self.0).is_ok() {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    }

    /// The program with everything that it starts. All of it ends when this is dropped.
    struct Started {
        program: Child,
        job: Job,
    }

    impl Started {
        fn new(mut command: Command) -> Result<Self, PortError> {
            let not_started = || rejected("gh was not started");
            let job = Job::new().ok_or_else(not_started)?;
            command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
            let program = command.spawn().map_err(|_| not_started())?;
            let started = Self { program, job };
            // It exists, but does not run before it is in the job. If that cannot be, it
            // is ended without having run.
            if !started.job.take_in(&started.program) {
                return Err(not_started());
            }
            if !resume(&started.program) {
                return Err(unclear("it is not known whether gh was started"));
            }
            Ok(started)
        }

        /// Its exit code, its output and its errors, all of them whole.
        fn wait(
            &mut self,
            deadline: Instant,
            most: usize,
        ) -> Result<(Option<i32>, [Vec<u8>; 2]), PortError> {
            let too_late = || unclear("gh did not end in time");
            let unread = || unclear("the answer of gh could not be read");
            let (send, receive) = channel();
            // Both at once: it would wait for whoever does not read.
            let is_read = match (self.program.stdout.take(), self.program.stderr.take()) {
                (Some(out), Some(err)) => {
                    read(out, most, 0, send.clone()) && read(err, most, 1, send)
                }
                _ => false,
            };
            if !is_read {
                return Err(unread());
            }
            let mut output = [Vec::new(), Vec::new()];
            for _ in 0..2 {
                let left = deadline.saturating_duration_since(Instant::now());
                let (which, bytes) = receive.recv_timeout(left).map_err(|_| too_late())?;
                let bytes: Vec<u8> = bytes.ok_or_else(unread)?;
                if bytes.len() > most {
                    return Err(unclear("the answer of gh is too long"));
                }
                output[which] = bytes;
            }
            loop {
                match self.program.try_wait() {
                    Ok(Some(status)) => return Ok((status.code(), output)),
                    Ok(None) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Ok(None) => return Err(too_late()),
                    Err(_) => return Err(unclear("the end of gh is not known")),
                }
            }
        }
    }

    impl Drop for Started {
        fn drop(&mut self) {
            self.job.end();
            // It may not be in the job.
            if self.program.kill().is_ok() {
                let _ = self.program.wait();
            }
        }
    }

    type Answer = (usize, Option<Vec<u8>>);

    /// Reads to the end, but no more than one byte over the limit. `None`: it failed.
    fn read(
        pipe: impl Read + Send + 'static,
        most: usize,
        which: usize,
        to: Sender<Answer>,
    ) -> bool {
        let read = move || {
            let mut bytes = Vec::new();
            let is_read = pipe.take(most as u64 + 1).read_to_end(&mut bytes).is_ok();
            let _ = to.send((which, is_read.then_some(bytes)));
        };
        thread::Builder::new().spawn(read).is_ok()
    }

    /// A job of Windows. All that is in it ends when its only handle is closed, which
    /// Windows does even if this process is ended from outside.
    struct Job(OwnedHandle);

    impl Job {
        fn new() -> Option<Self> {
            // SAFETY: both arguments may be null: no name, and a handle that is not
            // inherited, so the program cannot keep it open.
            let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if job.is_null() {
                return None;
            }
            // SAFETY: it was just made, is open, and belongs to nothing else.
            let job = Self(unsafe { OwnedHandle::from_raw_handle(job) });
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: the handle is open; the pointer and the size describe `limits`, which
            // is of the type that this kind of information has, and is only read.
            let is_set = unsafe {
                SetInformationJobObject(
                    job.0.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    std::mem::size_of_val(&limits) as u32,
                )
            };
            (is_set != 0).then_some(job)
        }

        fn take_in(&self, program: &Child) -> bool {
            // SAFETY: no pointers; both handles are open as long as what they are lent from.
            unsafe {
                AssignProcessToJobObject(self.0.as_raw_handle(), program.as_raw_handle()) != 0
            }
        }

        fn end(&self) {
            // SAFETY: no pointers; the handle is open as long as `self`.
            unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
        }
    }

    /// Lets the program run. The standard library does not give out its only thread, so
    /// that is looked up. `program` is still held, so its ID cannot mean another one.
    fn resume(program: &Child) -> bool {
        // SAFETY: no pointers.
        let threads = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if threads == INVALID_HANDLE_VALUE {
            return false;
        }
        // SAFETY: it was just made, is open, and belongs to nothing else.
        let threads = unsafe { OwnedHandle::from_raw_handle(threads) };
        let mut thread = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        // SAFETY: the handle is open, and `thread` can be written and says its own size.
        let mut is_one = unsafe { Thread32First(threads.as_raw_handle(), &mut thread) } != 0;
        while is_one {
            if thread.th32OwnerProcessID == program.id() {
                return resume_thread(thread.th32ThreadID);
            }
            // SAFETY: as above.
            is_one = unsafe { Thread32Next(threads.as_raw_handle(), &mut thread) } != 0;
        }
        false
    }

    fn resume_thread(id: u32) -> bool {
        // SAFETY: no pointers; a thread that is not there gives null.
        let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, id) };
        if thread.is_null() {
            return false;
        }
        // SAFETY: it was just opened, and belongs to nothing else.
        let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
        // SAFETY: no pointers; the handle is open. The answer is how often the thread was
        // held: once, by its creation.
        unsafe { ResumeThread(thread.as_raw_handle()) == 1 }
    }
}
