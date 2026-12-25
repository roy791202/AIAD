//! A child process together with everything it starts, so all of it can be ended.
pub(crate) use imp::{is_running, prepare, ProcessTree};

/// Windows job object. Closing it (on drop) also ends whatever is still in it.
#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, HANDLE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_SYNCHRONIZE,
    };

    /// `false` only if there is certainly no such process any more.
    pub(crate) fn is_running(pid: u32) -> bool {
        // SAFETY: no pointers; the handle is checked before it is used.
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if process.is_null() {
            // SAFETY: always callable. Any other error, like a refused access, means
            // that there is one.
            return unsafe { GetLastError() } != ERROR_INVALID_PARAMETER;
        }
        // An ended process stays known while somebody holds a handle to it.
        // SAFETY: the handle is open, and closed exactly once.
        unsafe {
            let ended = WaitForSingleObject(process, 0) == WAIT_OBJECT_0;
            CloseHandle(process);
            !ended
        }
    }

    pub(crate) struct ProcessTree(HANDLE);

    /// Without this a console program started by a program without a console, like
    /// `alert-monitor-task`, would open a window.
    pub(crate) fn prepare(cmd: &mut Command) {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    impl ProcessTree {
        /// Call right after spawning: processes started later join the job.
        pub(crate) fn adopt(child: &Child) -> io::Result<Self> {
            // SAFETY: both arguments are documented as optional.
            let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let tree = Self(job);
            // SAFETY: an all-zero limit structure is valid and means "no limit".
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: the pointer and size describe `limits`; both handles are open.
            let ok = unsafe {
                SetInformationJobObject(
                    tree.0,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    std::mem::size_of_val(&limits) as u32,
                ) != 0
                    && AssignProcessToJobObject(tree.0, child.as_raw_handle()) != 0
            };
            if ok {
                Ok(tree)
            } else {
                Err(io::Error::last_os_error())
            }
        }

        pub(crate) fn kill(&self) {
            // SAFETY: the job handle stays open until drop.
            unsafe { TerminateJobObject(self.0, 1) };
        }
    }

    impl Drop for ProcessTree {
        fn drop(&mut self) {
            // SAFETY: this is the only owner of the handle.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Unix process group led by the child.
#[cfg(unix)]
mod imp {
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};

    pub(crate) struct ProcessTree(u32);

    /// Not told apart here, so nothing is taken for ended.
    pub(crate) fn is_running(_pid: u32) -> bool {
        true
    }

    pub(crate) fn prepare(cmd: &mut Command) {
        cmd.process_group(0);
    }

    impl ProcessTree {
        pub(crate) fn adopt(child: &Child) -> io::Result<Self> {
            Ok(Self(child.id()))
        }

        pub(crate) fn kill(&self) {
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", self.0)])
                .status();
        }
    }
}
