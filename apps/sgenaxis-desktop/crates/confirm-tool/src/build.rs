//! Keeps the commit that the tool is built of, for the record. It is empty if that cannot be
//! told or if a source differs from it, and then the tool confirms nothing. This runs when
//! the tool is built; the tool itself starts nothing but `gh`.
use std::path::Path;
use std::process::Command;

/// From the folder of this crate: everything that the tool is made of.
const SOURCES: [&str; 7] = [
    "Cargo.toml",
    "src",
    "settings",
    "../authority",
    "../authority-runner",
    "../../Cargo.toml",
    "../../Cargo.lock",
];

fn main() {
    for source in SOURCES {
        println!("cargo:rerun-if-changed={source}");
    }
    // Is written to whenever another commit is checked out or made.
    let log = git(&["rev-parse", "--git-path", "logs/HEAD"]);
    if let Some(log) = log.filter(|log| Path::new(log).exists()) {
        println!("cargo:rerun-if-changed={log}");
    }
    let is_changed = git(&[&["status", "--porcelain", "--"], &SOURCES[..]].concat());
    let commit = git(&["rev-parse", "HEAD"]).filter(|_| is_changed.as_deref() == Some(""));
    let commit = commit.unwrap_or_default();
    println!("cargo:rustc-env=CONFIRM_TOOL_COMMIT={commit}");
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim_end().to_owned())
}
