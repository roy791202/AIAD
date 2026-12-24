//! `alert-monitor-task`: the same program as `alert-monitor` without a console
//! window, for the Windows schedule.
#![windows_subsystem = "windows"]
use eluslot_alert_monitor::adapters::runner::{run, System};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
    ExitCode::from(run(&args, &System, &mut out, &mut err))
}
