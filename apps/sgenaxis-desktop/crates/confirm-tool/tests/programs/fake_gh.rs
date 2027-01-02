//! Stands in for `gh` in `tests/gh_runner.rs`, which builds it and puts it into a folder of
//! its own. It writes down there how it was started, and then does what the file `plan`
//! says, one step a line. It connects nowhere.
use std::io::Write;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{env, fs};

#[link(name = "kernel32")]
extern "system" {
    fn QueryInformationJobObject(
        job: *mut u8,
        class: i32,
        information: *mut u32,
        length: u32,
        returned: *mut u32,
    ) -> i32;
    fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
}

/// The IDs of the processes in the job of this one; none without a job.
fn in_the_job() -> Vec<u32> {
    // How many there are and are listed, then their IDs of 64 bits each.
    let mut list = [0u32; 1000];
    // SAFETY: the pointer and the length describe `list`; no job means that of this process.
    let known = unsafe {
        let size = std::mem::size_of_val(&list) as u32;
        QueryInformationJobObject(
            std::ptr::null_mut(),
            3,
            list.as_mut_ptr(),
            size,
            std::ptr::null_mut(),
        )
    };
    assert!(cfg!(target_pointer_width = "64"));
    let listed = if known != 0 { list[1] as usize } else { 0 };
    list[2..].iter().step_by(2).take(listed).copied().collect()
}

/// What this program starts does not get its output, which Windows would hand on.
fn keep_output() {
    let handles = [
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ];
    for handle in handles {
        // SAFETY: no pointers; both stay open as long as this process.
        assert!(unsafe { SetHandleInformation(handle, 1, 0) } != 0);
    }
}

fn main() {
    let in_the_job = in_the_job();
    let program = env::current_exe().unwrap();
    let folder = program.parent().unwrap();
    let args: Vec<String> = env::args().skip(1).collect();
    match args[0].as_str() {
        "middle" => return middle(&program),
        "last" => return last(folder),
        _ => {}
    }
    let mut starts = fs::OpenOptions::new();
    let mut starts = starts
        .create(true)
        .append(true)
        .open(folder.join("starts"))
        .unwrap();
    writeln!(starts, "{}", args.join("\u{1f}")).unwrap();
    let mut settings: Vec<String> = env::vars().map(|(k, v)| format!("{k}={v}\n")).collect();
    settings.sort();
    fs::write(folder.join("settings"), settings.concat()).unwrap();
    let here = env::current_dir().unwrap();
    let files = fs::read_dir(&here).unwrap().count();
    fs::write(folder.join("here"), format!("{}\n{files}", here.display())).unwrap();
    fs::write(folder.join("job"), format!("{in_the_job:?}")).unwrap();
    // Like the real one, it may keep something in its folder.
    fs::write("config.yml", "version: 1").unwrap();
    let plan = fs::read_to_string(folder.join("plan")).unwrap();
    plan.lines().for_each(|step| follow(step, &program, folder));
    fs::write(folder.join("done"), "").unwrap();
}

fn follow(step: &str, program: &Path, folder: &Path) {
    let (what, value) = step.split_once(' ').unwrap_or((step, ""));
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    match what {
        "out" => out.write_all(value.as_bytes()).unwrap(),
        "err" => err.write_all(value.as_bytes()).unwrap(),
        "many" => out
            .write_all(&vec![b'a'; value.parse().unwrap()])
            .unwrap_or_default(),
        "many-err" => err
            .write_all(&vec![b'b'; value.parse().unwrap()])
            .unwrap_or_default(),
        "no-text" => out.write_all(&[b'a', 0xff, b'b']).unwrap(),
        "token" => {
            let token = env::var("GH_TOKEN").unwrap();
            write!(out, "<{token}>").unwrap();
            write!(err, "[{token}]").unwrap();
        }
        // One process that starts another and ends: nobody is the parent of the last one.
        "leaves" => {
            let mut middle = Command::new(program);
            if value == "silent" {
                keep_output();
                middle.stdout(Stdio::null()).stderr(Stdio::null());
            }
            assert!(middle.arg("middle").status().unwrap().success());
            while !folder.join("beat").exists() {
                sleep(Duration::from_millis(5));
            }
        }
        // Nothing more can come, but it does not end.
        "closes" => {
            for handle in [out.as_raw_handle(), err.as_raw_handle()] {
                // SAFETY: it is open, and nothing is written after this.
                drop(unsafe { OwnedHandle::from_raw_handle(handle) });
            }
        }
        "hang" => {
            // All before it was done.
            fs::write(folder.join("done"), "").unwrap();
            sleep(Duration::from_secs(600));
        }
        "exit" => std::process::exit(value.parse().unwrap()),
        _ => panic!("{step}"),
    }
}

fn middle(program: &Path) {
    let mut last = Command::new(program);
    last.arg("last").stdin(Stdio::null()).spawn().unwrap();
}

/// Shows for a while that it is running.
fn last(folder: &Path) {
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(600) {
        let _ = fs::write(folder.join("beat"), since.elapsed().as_nanos().to_string());
        sleep(Duration::from_millis(20));
    }
}
