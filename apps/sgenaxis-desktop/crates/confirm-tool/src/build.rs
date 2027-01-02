//! Keeps the commit that the tool is built of, for the record. It is empty if anything about
//! it is not clear, and then the tool confirms nothing. This runs when the tool is built; the
//! tool itself starts nothing but `gh`.
use std::path::Path;
use std::process::Command;

/// From the root of the repository: all that the tool is made of.
const SOURCES: [&str; 8] = [
    "apps/sgenaxis-desktop/crates/confirm-tool/Cargo.toml",
    "apps/sgenaxis-desktop/crates/confirm-tool/src",
    "apps/sgenaxis-desktop/crates/confirm-tool/settings",
    "apps/sgenaxis-desktop/crates/authority",
    "apps/sgenaxis-desktop/crates/authority-runner",
    "apps/sgenaxis-desktop/Cargo.toml",
    "apps/sgenaxis-desktop/Cargo.lock",
    ".gitattributes",
];

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    for source in SOURCES {
        println!("cargo:rerun-if-changed={}", root.join(source).display());
    }
    if let Some(log) = log_of(&root) {
        println!("cargo:rerun-if-changed={log}");
    }
    let commit = commit_of(&root).unwrap_or_default();
    println!("cargo:rustc-env=CONFIRM_TOOL_COMMIT={commit}");
}

/// Is written to whenever another commit is checked out or made.
fn log_of(root: &Path) -> Option<String> {
    let path = ["--path-format=absolute", "--git-path", "logs/HEAD"];
    let log = git(root, &[&["rev-parse"][..], &path].concat())?;
    Path::new(&log).is_file().then_some(log)
}

/// The commit that all sources are of, just as they are on the disk. `None` if one of them
/// is new, changed, not kept by Git, or if it is not certain that Git would tell.
pub fn commit_of(root: &Path) -> Option<String> {
    let root = root.canonicalize().ok()?;
    // Without it nobody would notice another commit, and the one of an earlier build would
    // stay.
    log_of(&root)?;
    // It has to be the repository itself, not a copy that lies in another one.
    let top = git(&root, &["rev-parse", "--show-toplevel"])?;
    if Path::new(&top).canonicalize().ok()? != root {
        return None;
    }
    let of = |command: &[&str]| git(&root, &[command, &["--"], &SOURCES].concat());
    let status = [
        "status",
        "--porcelain",
        "--ignored",
        "--untracked-files=all",
    ];
    if !of(&status)?.is_empty() {
        return None;
    }
    // `H`: kept and looked at. Git can be told to leave changes of a file out; then there is
    // another letter.
    let kept = of(&["ls-files", "-v"])?;
    let is_kept = |source: &str| {
        let is_it = |line: &str| {
            let path = line
                .strip_prefix("H ")
                .and_then(|path| path.strip_prefix(source));
            path.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        kept.lines().any(is_it)
    };
    if !kept.lines().all(|line| line.starts_with("H ")) || !SOURCES.into_iter().all(is_kept) {
        return None;
    }
    let commit = git(&root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let is_commit = commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit());
    is_commit.then_some(commit)
}

/// What is set for the user or around this process must not change the answer.
fn git(root: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_uppercase().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    let settings = [
        "--no-replace-objects",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.untrackedCache=false",
        "-c",
        "core.checkStat=default",
        "-c",
        "core.trustctime=true",
        "-c",
        "core.quotePath=false",
    ];
    command.args(settings).args(args).current_dir(root);
    let output = command.output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim_end().to_owned())
}
