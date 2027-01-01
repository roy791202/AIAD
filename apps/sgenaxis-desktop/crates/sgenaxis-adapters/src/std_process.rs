//! Thin ProcessPort via `std::process::Command` — real Agent CLI spawn seam (PD-EXEC-LIVE-01).
//!
//! Spawns with piped stdout／stderr; background reader threads fill buffers for
//! non-blocking [`ProcessPort::try_read`]. No arbitrary shell — caller supplies
//! an explicit program path + argv (never `cmd.exe /c` unless the approved
//! settings path is literally that program).

use std::collections::HashMap;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use eluslot_ports::{PortError, ProcessId, ProcessOutput, ProcessPort, StreamCompletion};

#[derive(Default)]
struct PipeCapture {
    bytes: Vec<u8>,
    completion: StreamCompletion,
}

struct TrackedChild {
    child: Option<Child>,
    exit_code: Option<i32>,
    stdout: Arc<Mutex<PipeCapture>>,
    stderr: Arc<Mutex<PipeCapture>>,
}

/// Real process launcher implementing [`ProcessPort`].
pub struct StdProcess {
    next_id: u64,
    children: HashMap<u64, TrackedChild>,
}

impl Default for StdProcess {
    fn default() -> Self {
        Self::new()
    }
}

impl StdProcess {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            children: HashMap::new(),
        }
    }
}

#[cfg(windows)]
fn is_script(program: &str) -> bool {
    std::path::Path::new(program)
        .extension()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("cmd") || kind.eq_ignore_ascii_case("bat"))
}

fn spawn_pipe_reader(mut pipe: impl Read + Send + 'static, buf: Arc<Mutex<PipeCapture>>) {
    thread::spawn(move || {
        let mut tmp = [0u8; 4096];
        loop {
            match pipe.read(&mut tmp) {
                Ok(0) => {
                    if let Ok(mut g) = buf.lock() {
                        g.completion = StreamCompletion::Eof;
                    }
                    break;
                }
                Ok(n) => {
                    if let Ok(mut g) = buf.lock() {
                        g.bytes.extend_from_slice(&tmp[..n]);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    if let Ok(mut g) = buf.lock() {
                        g.completion = StreamCompletion::Error(e.to_string());
                    }
                    break;
                }
            }
        }
    });
}

fn drain_capture(g: &mut PipeCapture) -> (String, StreamCompletion) {
    let bytes = std::mem::take(&mut g.bytes);
    (String::from_utf8_lossy(&bytes).into_owned(), g.completion.clone())
}

#[cfg(test)]
fn take_utf8(buf: &Arc<Mutex<PipeCapture>>) -> (String, StreamCompletion) {
    match buf.lock() {
        Ok(mut g) => drain_capture(&mut g),
        Err(_) => (String::new(), StreamCompletion::Error("output capture mutex poisoned".into())),
    }
}

impl ProcessPort for StdProcess {
    fn start(
        &mut self,
        program: &str,
        args: &[&str],
        cwd: Option<&str>,
    ) -> Result<ProcessId, PortError> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        if is_script(program) {
            // Such a file finds other programs by the search path, not in the current folder.
            cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| PortError::Process(format!("{program}: {e}")))?;

        let stdout_buf = Arc::new(Mutex::new(PipeCapture::default()));
        let stderr_buf = Arc::new(Mutex::new(PipeCapture::default()));
        if let Some(out) = child.stdout.take() {
            spawn_pipe_reader(out, Arc::clone(&stdout_buf));
        }
        if let Some(err) = child.stderr.take() {
            spawn_pipe_reader(err, Arc::clone(&stderr_buf));
        }

        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.children.insert(
            id,
            TrackedChild {
                child: Some(child),
                exit_code: None,
                stdout: stdout_buf,
                stderr: stderr_buf,
            },
        );
        Ok(ProcessId(id))
    }

    fn try_wait(&mut self, id: ProcessId) -> Result<Option<i32>, PortError> {
        let tracked = self
            .children
            .get_mut(&id.0)
            .ok_or_else(|| PortError::NotFound(format!("process {}", id.0)))?;
        if let Some(code) = tracked.exit_code {
            return Ok(Some(code));
        }
        let child = tracked
            .child
            .as_mut()
            .ok_or_else(|| PortError::Other(format!("process {} missing child", id.0)))?;
        match child.try_wait() {
            Ok(Some(status)) => {
                let code = status.code().unwrap_or(-1);
                tracked.exit_code = Some(code);
                tracked.child = None;
                Ok(Some(code))
            }
            Ok(None) => Ok(None),
            Err(e) => Err(PortError::Process(e.to_string())),
        }
    }

    fn cancel(&mut self, id: ProcessId) -> Result<(), PortError> {
        let Some(tracked) = self.children.get_mut(&id.0) else {
            return Ok(()); // already gone — idempotent
        };
        if tracked.exit_code.is_some() {
            return Ok(());
        }
        if let Some(mut child) = tracked.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            tracked.exit_code = Some(-1);
        }
        Ok(())
    }

    fn try_read(&mut self, id: ProcessId) -> Result<ProcessOutput, PortError> {
        let tracked = self
            .children
            .get(&id.0)
            .ok_or_else(|| PortError::NotFound(format!("process {}", id.0)))?;
        let mut out = tracked.stdout.lock()
            .map_err(|_| PortError::Process("stdout capture mutex poisoned".into()))?;
        let mut err = tracked.stderr.lock()
            .map_err(|_| PortError::Process("stderr capture mutex poisoned".into()))?;
        let (stdout, stdout_completion) = drain_capture(&mut out);
        let (stderr, stderr_completion) = drain_capture(&mut err);
        Ok(ProcessOutput { stdout, stderr, stdout_completion, stderr_completion })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn std_process_echo_stdout_and_exit_code() {
        let mut proc = StdProcess::new();
        #[cfg(windows)]
        let id = proc
            .start("cmd", &["/C", "echo hello-live"], None)
            .expect("start");
        #[cfg(not(windows))]
        let id = proc
            .start("sh", &["-c", "echo hello-live"], None)
            .expect("start");

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut stdout = String::new();
        let mut code = None;
        while Instant::now() < deadline {
            let out = proc.try_read(id).expect("read");
            stdout.push_str(&out.stdout);
            if let Some(c) = proc.try_wait(id).expect("wait") {
                // Final drain after exit.
                let tail = proc.try_read(id).expect("final read");
                stdout.push_str(&tail.stdout);
                code = Some(c);
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(code, Some(0));
        assert!(
            stdout.contains("hello-live"),
            "stdout was {stdout:?}"
        );
    }

    #[cfg(windows)]
    fn output(program: &str, args: &[&str], cwd: &std::path::Path) -> String {
        let mut proc = StdProcess::new();
        let id = proc.start(program, args, cwd.to_str()).expect("start");
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut text = String::new();
        loop {
            let out = proc.try_read(id).expect("read");
            text.push_str(&out.stdout);
            if out.stdout_completion == StreamCompletion::Eof {
                return text;
            }
            assert!(Instant::now() < deadline, "still running");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// The project stays the current folder, but it is no place to look for programs.
    #[cfg(windows)]
    #[test]
    fn a_script_finds_programs_by_the_search_path_only() {
        const NAME: &str = "NoDefaultCurrentDirectoryInExePath";
        if std::env::var_os(NAME).is_some() {
            // Set already where the tests run: run this one again without it.
            let this = "std_process::tests::a_script_finds_programs_by_the_search_path_only";
            let done = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", this])
                .env_remove(NAME)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&done.stdout);
            assert!(done.status.success() && text.contains("1 passed"), "{text}");
            return;
        }
        let temp = std::env::temp_dir().join(format!("eluslot-script-{}", std::process::id()));
        let project = temp.join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("eluslot-helper.cmd"), "@echo from-project\r\n").unwrap();
        let script = format!("@echo [%{NAME}%]\r\n@cd\r\n@call eluslot-helper\r\n");
        for name in ["tool.cmd", "TOOL2.BAT"] {
            let tool = temp.join(name);
            std::fs::write(&tool, &script).unwrap();
            let text = output(tool.to_str().unwrap(), &[], &project);
            assert!(text.contains("[1]"), "{name}: {text}");
            assert!(text.contains(project.to_str().unwrap()), "{name}: {text}");
            assert!(!text.contains("from-project"), "{name}: {text}");
        }
        // Other programs get the environment as it is.
        let text = output("cmd.exe", &["/C", &format!("echo [%{NAME}%]")], &project);
        assert!(text.contains(&format!("[%{NAME}%]")), "{text}");
        std::fs::remove_dir_all(&temp).unwrap();
    }

    #[test]
    fn std_process_cancel_running() {
        let mut proc = StdProcess::new();
        #[cfg(windows)]
        let id = proc
            .start("cmd", &["/C", "ping -n 30 127.0.0.1 >nul"], None)
            .expect("start");
        #[cfg(not(windows))]
        let id = proc.start("sleep", &["30"], None).expect("start");

        // Still running briefly.
        assert_eq!(proc.try_wait(id).expect("wait"), None);
        proc.cancel(id).expect("cancel");
        assert_eq!(proc.try_wait(id).expect("after cancel"), Some(-1));
    }
}

#[cfg(test)]
#[path = "process_lifecycle_tests.rs"]
mod process_lifecycle_tests;
