//! `alert-monitor board restore` (PD-ALERT-BOARD-RESTORE-01, 03 §3.4): the Owner puts the
//! board back to the last commit, so that git can update it. Only what the monitor
//! wrote may go; whatever cannot be told apart counts as somebody's work.
use crate::adapters::runner::{Outside, FAILED};
use std::ffi::OsString;
use std::io::Write;

/// `args` is what follows `board`.
pub(super) fn run<O: Outside>(
    _args: &[OsString],
    _outside: &O,
    _out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let _ = writeln!(err, "alert-monitor: board restore is not made yet");
    FAILED
}
