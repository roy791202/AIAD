//! `alert-monitor`: hands the arguments to the runner and returns its exit code.
use eluslot_alert_monitor::adapters::runner::{run, System};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
    ExitCode::from(run(&args, &System, &mut out, &mut err))
}
