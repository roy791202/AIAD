//! The program of the verifier. All that it does is in the library.
use eluslot_authority_runner::clock::SystemClock;
use eluslot_confirm_tool::gh_runner::{GhRunner, GH, LIMITS};
use eluslot_confirm_tool::{folders, run, Outside};
use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let ended = run(
        std::env::args_os().skip(1),
        std::io::stdin().lock(),
        &Outside {
            runner: &|work| Ok(Box::new(GhRunner::new(GH, work, LIMITS)?)),
            clock: &SystemClock,
            folders: folders::BUILT_IN,
            built_of: env!("CONFIRM_TOOL_COMMIT"),
        },
    );
    let out = std::io::stdout().lock().write_all(ended.out.as_bytes());
    let err = std::io::stderr().lock().write_all(ended.err.as_bytes());
    // A record that was not written in full is none.
    let is_told = out.is_ok() && err.is_ok();
    ExitCode::from(if is_told { ended.code } else { 2 })
}
