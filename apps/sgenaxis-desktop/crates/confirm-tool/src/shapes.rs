//! Everything that a step of a workflow may look like: what the three required workflows of
//! this repository have today, and nothing else. A line has to be one of these from its first
//! to its last sign, in this shell and in this folder. A workflow that needs another form
//! adds it here, with the step that needs it, in a pull request of its own.
//!
//! In a line, `<…>` stands for a value of one kind:
//! - `<script>`: a file of the repository that ends with `.py`, seen from its root;
//! - `<tests>`: one or more of them, each right in `tests/`;
//! - `<test>`: one of them, named without `tests/`;
//! - `<name>`: a package or an example of the workspace;
//! - `<version>`: digits and dots.
use crate::text::is_plain_path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Bash,
    PowerShell,
}

#[derive(Debug)]
pub struct Shape {
    /// The workflow and the step that need it.
    pub needed_by: (&'static str, &'static str),
    pub shell: Shell,
    pub folder: &'static str,
    pub line: &'static str,
    /// What the program looks for by itself, seen from the folder.
    pub loads: &'static [&'static str],
}

pub const ROOT: &str = "";
pub const APP: &str = "apps/sgenaxis-desktop";
pub const HOST: &str = "apps/sgenaxis-desktop/src-tauri";

const GUARD: &str = "ai-dev-guard.yml";
const GATE: &str = "pr-gate.yml";
const RUST: &str = "rust-gate.yml";

const VERSIONS: (&str, &str) = (RUST, "Record runtime versions");
const HELPERS: (&str, &str) = (RUST, "Build native fixture helpers");
const TOOLS: (&str, &str) = (RUST, "Install acceptance fixture tools");
const PREPARED: (&str, &str) = (RUST, "Prepare isolated real MSI fixture");

const fn shape(
    needed_by: (&'static str, &'static str),
    shell: Shell,
    folder: &'static str,
    line: &'static str,
    loads: &'static [&'static str],
) -> Shape {
    Shape {
        needed_by,
        shell,
        folder,
        line,
        loads,
    }
}

use Shell::{Bash, PowerShell};

#[rustfmt::skip]
pub const SHAPES: &[Shape] = &[
    shape((GUARD, "Board / Task / BDD / spec / version checks"), PowerShell, ROOT,
        "./.github/ai-dev-guard/guard.ps1", &[".github/ai-dev-guard/guard.ps1"]),
    shape((GUARD, "npm test"), Bash, APP,
        "if [ -f package-lock.json ]; then npm ci; else npm install; fi",
        &["package-lock.json", "package.json"]),
    shape((GUARD, "npm test"), Bash, APP, "npm test --if-present", &["package.json"]),
    shape((GUARD, "npm test"), Bash, APP, "node --test ui/*test.cjs", &["ui"]),
    shape((GATE, "Install pytest (PR subset)"), Bash, ROOT,
        "pip install \"pytest==<version>\"", &[]),
    shape((GATE, "Run PR gate (lint + unit subset)"), Bash, ROOT, "python -I <script>", &[]),
    shape(VERSIONS, PowerShell, ROOT, "python --version", &[]),
    shape(VERSIONS, PowerShell, ROOT, "rustc --version --verbose", &[]),
    shape(VERSIONS, PowerShell, ROOT, "cargo --version", &[]),
    shape(VERSIONS, PowerShell, ROOT, "if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }", &[]),
    shape((RUST, "Validate baseline gate"), PowerShell, ROOT,
        "python -I -m unittest discover -s tests -p <test> -v", &["tests"]),
    shape(HELPERS, PowerShell, APP,
        "cargo build -p <name> --example <name> --locked", &["Cargo.toml"]),
    shape(HELPERS, PowerShell, APP, "if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }", &[]),
    shape(HELPERS, PowerShell, APP,
        "$artifacts = cargo test -p <name> --example <name> --no-run --message-format=json --locked",
        &["Cargo.toml"]),
    shape(HELPERS, PowerShell, APP,
        "$helper = $artifacts | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.reason -eq 'compiler-artifact' -and $_.executable } | Select-Object -Last 1",
        &[]),
    shape(HELPERS, PowerShell, APP,
        "if (-not $helper -or -not (Test-Path -LiteralPath $helper.executable)) { throw 'checkpoint helper missing' }",
        &[]),
    shape(HELPERS, PowerShell, APP,
        "$normal = (Resolve-Path 'target/debug/examples/file_commit_probe.exe').Path", &[]),
    shape(HELPERS, PowerShell, APP,
        "\"FILE_COMMIT_PROBE_PATH=$normal\" >> $env:GITHUB_ENV", &[]),
    shape(HELPERS, PowerShell, APP,
        "\"FILE_COMMIT_CHECKPOINT_PROBE_PATH=$($helper.executable)\" >> $env:GITHUB_ENV", &[]),
    shape((RUST, "Rust workspace"), PowerShell, APP,
        "cargo test --workspace --locked", &["Cargo.toml"]),
    shape((RUST, "EXEC feature matrix"), PowerShell, APP,
        "cargo test -p <name> --all-features --lib --locked", &["Cargo.toml"]),
    shape((RUST, "Independent Tauri host"), PowerShell, HOST,
        "cargo test --lib --locked", &["Cargo.toml"]),
    shape(TOOLS, PowerShell, ROOT, "python -I -m pip install pytest==<version>", &[]),
    shape(TOOLS, PowerShell, ROOT, "dotnet tool install --global wix --version <version>", &[]),
    shape((RUST, "Build real packaging fixture source"), PowerShell, HOST,
        "cargo build --release --locked", &["Cargo.toml"]),
    shape(PREPARED, PowerShell, ROOT,
        "$fixture = Join-Path $env:RUNNER_TEMP 'pr1-packaging-fixture'", &[]),
    shape(PREPARED, PowerShell, ROOT, "python -I <script> --output $fixture", &[]),
    shape(PREPARED, PowerShell, ROOT,
        "\"ELUSLOT_PACKAGING_TEST_ROOT=$fixture\" >> $env:GITHUB_ENV", &[]),
    // The root, where the modules are looked for, has a rule of its own.
    shape((RUST, "Retained acceptance and guard tests"), PowerShell, ROOT,
        "python -I -m pytest -o pythonpath=. <tests> -q", &["tests"]),
];

/// `runs-on` and `shell` of a step, and what runs its lines then.
pub const SYSTEMS: [(&str, Option<&str>, Shell); 5] = [
    ("ubuntu-latest", None, Bash),
    ("ubuntu-latest", Some("bash"), Bash),
    ("ubuntu-latest", Some("pwsh"), PowerShell),
    ("windows-latest", None, PowerShell),
    ("windows-latest", Some("pwsh"), PowerShell),
];

pub const OF_WORKFLOW: [&str; 5] = ["name", "on", "permissions", "concurrency", "jobs"];
pub const OF_JOB: [&str; 4] = ["name", "runs-on", "timeout-minutes", "steps"];
/// Of a step that runs lines, and of one that uses an action.
pub const OF_RUN: [&str; 6] = ["name", "if", "shell", "working-directory", "env", "run"];
pub const OF_USES: [&str; 4] = ["name", "if", "uses", "with"];

/// The only condition of a step.
pub const CONDITION: &str = "${{ hashFiles('apps/sgenaxis-desktop/package.json') != '' }}";

/// Actions of others that read no file of the repository, and their only setting, which is a
/// number or a version.
pub const ACTIONS: [(&str, Option<&str>); 4] = [
    ("actions/checkout@v4", Some("fetch-depth")),
    ("actions/setup-python@v5", Some("python-version")),
    ("actions/setup-node@v4", Some("node-version")),
    ("dtolnay/rust-toolchain@stable", None),
];

/// The variables of a step with their values, and the file that a value names.
#[rustfmt::skip]
pub const VARIABLES: [(&str, &str, Option<&str>); 6] = [
    ("BOARD_PATH", "docs/board.json", Some("docs/board.json")),
    ("BASE_SHA", "${{ github.event.pull_request.base.sha }}", None),
    ("PR_TITLE", "${{ github.event.pull_request.title }}", None),
    ("HEAD_REF", "${{ github.event.pull_request.head.ref }}", None),
    ("PR_LABELS", "${{ join(github.event.pull_request.labels.*.name, ',') }}", None),
    ("PYTEST_DISABLE_PLUGIN_AUTOLOAD", "1", None),
];

impl Shape {
    /// The files that the line names, if it has this shape.
    pub fn files_of(&self, line: &str) -> Option<Vec<String>> {
        let mut files = Vec::new();
        let mut words = line.split(' ').peekable();
        for part in self.line.split(' ') {
            let word = words.next()?;
            let Some((before, (kind, behind))) = part
                .split_once('<')
                .and_then(|(before, rest)| Some((before, rest.split_once('>')?)))
            else {
                if word != part {
                    return None;
                }
                continue;
            };
            let value = word.strip_prefix(before)?.strip_suffix(behind)?;
            let is_known = match kind {
                "script" => is_script(value),
                "test" => is_test(value),
                "tests" => is_named_test(value),
                "name" => is_name(value),
                "version" => is_version(value),
                _ => false,
            };
            if !is_known {
                return None;
            }
            match kind {
                "script" | "tests" => files.push(value.to_owned()),
                "test" => files.push(format!("tests/{value}")),
                _ => {}
            }
            if kind == "tests" {
                while let Some(word) = words.next_if(|word| is_named_test(word)) {
                    files.push(word.to_owned());
                }
            }
        }
        words.next().is_none().then_some(files)
    }
}

fn is_script(text: &str) -> bool {
    is_plain_path(text) && text.ends_with(".py")
}

fn is_test(text: &str) -> bool {
    is_script(text) && !text.contains('/')
}

fn is_named_test(text: &str) -> bool {
    text.strip_prefix("tests/").is_some_and(is_test)
}

fn is_name(text: &str) -> bool {
    is_plain_path(text) && !text.contains(['/', '.'])
}

pub(crate) fn is_version(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
        && text.chars().all(|c| c.is_ascii_digit() || c == '.')
}
