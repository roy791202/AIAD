//! Pure gate-weakening rule (AT-G1): does a diff touch a protected path, or leave the folders
//! of the product?
//!
//! Paths are compared component by component after reading them the way Windows, macOS and
//! git may open them. What cannot be read for certain counts as a hit.
use super::contracts::is_clear_text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffScopeVerdict {
    Ordinary,
    /// The diff touches a protected path. `path` is the first entry of the diff that does,
    /// as it was given.
    GateWeakening {
        path: String,
    },
    /// No protected path, but not all of the diff lies in the product folders. `path` is the
    /// first entry that does not, as it was given.
    OutsideProductFolders {
        path: String,
    },
}

/// Folders and files that decide what the required checks and the hooks do, or what the AI
/// agents are told, wherever they are.
const PROTECTED_NAMES: [&str; 50] = [
    // guard, workflows, hooks, AI hooks and reviewers
    ".github",
    ".githooks",
    ".ai-hooks",
    ".claude",
    ".cursor",
    "CODEOWNERS",
    // rules for the AI agents, and where they are generated from
    "AGENTS.md",
    "AGENTS.override.md",
    "CLAUDE.md",
    "CLAUDE.local.md",
    "GEMINI.md",
    ".agents",
    ".clinerules",
    ".windsurf",
    ".windsurfrules",
    ".cursorrules",
    // settings of git
    ".gitattributes",
    ".gitmodules",
    ".lfsconfig",
    // settings of pytest
    "conftest.py",
    "pytest.ini",
    ".pytest.ini",
    "pytest.toml",
    ".pytest.toml",
    "pyproject.toml",
    "setup.cfg",
    "tox.ini",
    // what Python loads by itself
    "sitecustomize.py",
    "usercustomize.py",
    "__pycache__",
    // settings of cargo and rustup
    ".cargo",
    "rust-toolchain",
    "rust-toolchain.toml",
    // packages of npm, dotnet and wix, and what node loads or starts by name
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    ".npmrc",
    "binding.gyp",
    "node_modules",
    "node.js",
    "npm.js",
    "npx.js",
    "nuget.config",
    "global.json",
    "dotnet-tools.json",
    "Directory.Build.props",
    "Directory.Build.targets",
    "Directory.Build.rsp",
    "Directory.Packages.props",
    ".wix",
];

/// Protected besides the names above, in the notation of the settings. The folders hold
/// what the checks start or import. They are listed whole, since a new file can matter as
/// much as a changed one. `tests/diff_scope.rs` follows the references from the workflows
/// and hooks.
const PROTECTED_PATHS: [&str; 26] = [
    "*.feature",
    "scripts/",
    "tests/",
    "tools/board/",
    "tools/skills/",
    "tools/validate-board.ps1",
    // the authority rules themselves
    "apps/sgenaxis-desktop/crates/authority/",
    // the snapshot of the rules for the AI agents
    "AI_INSTRUCTIONS/",
    // imported or started by those tests and scripts
    "sgenaxis/",
    "packaging/windows/wix/",
    // compiled Python and path settings
    "*.pyc",
    "*.pyd",
    "*.pth",
    // results of a build, which cargo may take as they are
    "apps/sgenaxis-desktop/target/",
    "apps/sgenaxis-desktop/src-tauri/target/",
    // programs that Windows starts or loads by name
    "*.exe",
    "*.com",
    "*.bat",
    "*.cmd",
    "*.vbs",
    "*.vbe",
    "*.jse",
    "*.wsf",
    "*.wsh",
    "*.msc",
    "*.dll",
];

/// Folders with such names belong to installed Python packages. All they hold counts, at any
/// depth.
const FOLDER_ENDINGS: [&str; 2] = [".dist-info", ".egg-info"];

/// The checks run Python in the root of the repository, so its modules and packages count
/// as part of them.
const ROOT_MODULE_ENDINGS: [&str; 3] = [".py", ".pyw", ".so"];
const PACKAGE_FILE: &str = "__init__";

/// The folders of the product (Owner, 2026-12-25): a merge that changes anything else is not
/// authorized here. No list of protected paths is ever complete, so this does not rest on
/// one, and no setting adds to it.
const PRODUCT_FOLDERS: [&str; 2] = ["apps", "docs"];

/// What an entry of the protected list covers.
enum Rule {
    /// A file, or a folder with all it holds.
    Path(Vec<String>),
    /// A file or folder with this name, at any depth.
    Name(String),
    /// Every file whose name ends like this.
    Ending(String),
    /// Every file or folder whose name ends like this, with all it holds, at any depth.
    AnyEnding(String),
    /// Every such file in the root of the repository.
    RootEnding(String),
    /// A file with this name, whatever its extension, in a folder of the root.
    RootPackage(String),
}

/// `protected` adds to the built-in list and cannot take anything from it. An entry is a
/// file, a folder with a closing `/`, or `*.extension`; one that cannot be read may stand for
/// anything, so every path is a hit then. What no entry covers still has to lie in the
/// product folders. Both sides of a rename have to be in `paths`. An
/// empty `paths` says nothing about the change, which the caller has to refuse.
pub fn classify_diff(paths: &[String], protected: &[String]) -> DiffScopeVerdict {
    let rules = read_rules(protected);
    let is_hit = |path: &&String| match (&rules, read_path(path)) {
        (Some(rules), Some(parts)) => rules.iter().any(|rule| covers(rule, &parts)),
        _ => true,
    };
    if let Some(path) = paths.iter().find(is_hit) {
        return DiffScopeVerdict::GateWeakening { path: path.clone() };
    }
    match paths.iter().find(|path| !is_in_product(path)) {
        Some(path) => DiffScopeVerdict::OutsideProductFolders { path: path.clone() },
        None => DiffScopeVerdict::Ordinary,
    }
}

/// Only the plain spelling that git itself uses counts: nothing is normalised here.
fn is_in_product(path: &str) -> bool {
    let Some((folder, rest)) = path.split_once('/') else {
        return false;
    };
    let is_plain = |part: &str| !["", ".", ".."].contains(&part);
    PRODUCT_FOLDERS.contains(&folder) && !path.contains('\\') && rest.split('/').all(is_plain)
}

fn read_rules(protected: &[String]) -> Option<Vec<Rule>> {
    let names = PROTECTED_NAMES.into_iter();
    let names = names.map(|name| read_name(name).map(Rule::Name));
    let configured = protected.iter().map(String::as_str);
    let paths = PROTECTED_PATHS.into_iter().chain(configured);
    let modules = ROOT_MODULE_ENDINGS.into_iter();
    let modules = modules.map(|ending| read_name(ending).map(Rule::RootEnding));
    let package = std::iter::once(read_name(PACKAGE_FILE).map(Rule::RootPackage));
    let folders = FOLDER_ENDINGS.into_iter();
    let folders = folders.map(|ending| read_name(ending).map(Rule::AnyEnding));
    let built_in = names.chain(modules).chain(package).chain(folders);
    built_in.chain(paths.map(read_entry)).collect()
}

fn read_entry(entry: &str) -> Option<Rule> {
    if let Some(ending) = entry.strip_prefix('*') {
        let is_extension = ending.starts_with('.') && ending.is_ascii();
        let is_one_name = !ending.contains(['/', '\\']) && is_clear_text(ending);
        return (is_extension && is_one_name)
            .then(|| read_name(ending))?
            .map(Rule::Ending);
    }
    // No component is left of `./`: the whole repository, so everything is a hit.
    read_path(entry).map(Rule::Path)
}

fn covers(rule: &Rule, parts: &[String]) -> bool {
    match rule {
        // The shorter one decides: below a protected folder, or a folder above that became
        // a file, a link or a submodule.
        Rule::Path(protected) => protected.iter().zip(parts).all(|(a, b)| is_same(a, b)),
        Rule::Name(protected) => parts.contains(protected),
        Rule::Ending(ending) => parts.last().is_some_and(|name| name.ends_with(ending)),
        Rule::AnyEnding(ending) => parts.iter().any(|name| name.ends_with(ending)),
        Rule::RootEnding(ending) => matches!(parts, [name] if name.ends_with(ending)),
        Rule::RootPackage(stem) => {
            matches!(parts, [_, name] if name.split('.').next() == Some(stem))
        }
    }
}

/// The components from the root of the repository, ready to compare. `None` if the path is
/// absolute, leaves the repository or cannot be told from another one.
fn read_path(text: &str) -> Option<Vec<String>> {
    let text = text.replace('\\', "/");
    if !is_clear_text(&text) || text.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(read_name(part)?),
        }
    }
    Some(parts)
}

/// One component without what Windows ignores, in one letter case. `None` for what Windows
/// reads as something else than a name: drives, streams, wildcards, quotes and short names
/// such as `VALIDA~1.PS1`; also for characters that may be written in another way.
fn read_name(part: &str) -> Option<String> {
    let has_short_form = part
        .split('~')
        .skip(1)
        .any(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    let is_uncertain = |c: char| "<>:\"|?*".contains(c) || !is_surely_composed(c);
    // Windows drops closing dots and blanks. Opening blanks count, but only by mistake.
    let name = part.trim_end_matches(['.', ' ']).trim_start_matches(' ');
    let is_readable = !has_short_form && !name.contains(is_uncertain) && !name.is_empty();
    is_readable.then(|| fold_case(name))
}

/// One letter case for all. Lower case first, since some characters reach their common form
/// only that way: `ẞ` and `SS`, or the Kelvin sign and `K`. The dot that `İ` leaves behind is
/// dropped.
fn fold_case(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .flat_map(char::to_uppercase)
        .filter(|c| *c != '\u{307}')
        .collect()
}

/// Two composed names can still differ in the order of marks that do not compose. No table
/// of their classes is kept here, so the same characters in any order count as the same.
fn is_same(one: &str, other: &str) -> bool {
    let sorted = |name: &str| {
        let mut characters: Vec<char> = name.chars().collect();
        characters.sort_unstable();
        characters
    };
    one == other || (!one.is_ascii() && sorted(one) == sorted(other))
}

/// Whether the character has only one spelling: `NFC_Quick_Check` is Yes in Unicode 18.0.0.
/// Text of such characters alone is composed (NFC). Check the table against
/// `DerivedNormalizationProps.txt` when moving to another version.
fn is_surely_composed(c: char) -> bool {
    // The table is sorted: only the last range that starts at or before `c` can hold it.
    let after = MAY_BE_DECOMPOSED.partition_point(|(first, _)| *first <= c);
    after == 0 || MAY_BE_DECOMPOSED[after - 1].1 < c
}

/// The characters for which `NFC_Quick_Check` is No or Maybe.
const MAY_BE_DECOMPOSED: [(char, char); 119] = [
    ('\u{300}', '\u{304}'),
    ('\u{306}', '\u{30c}'),
    ('\u{30f}', '\u{30f}'),
    ('\u{311}', '\u{311}'),
    ('\u{313}', '\u{314}'),
    ('\u{31b}', '\u{31b}'),
    ('\u{323}', '\u{328}'),
    ('\u{32d}', '\u{32e}'),
    ('\u{330}', '\u{331}'),
    ('\u{338}', '\u{338}'),
    ('\u{340}', '\u{345}'),
    ('\u{374}', '\u{374}'),
    ('\u{37e}', '\u{37e}'),
    ('\u{387}', '\u{387}'),
    ('\u{653}', '\u{655}'),
    ('\u{93c}', '\u{93c}'),
    ('\u{958}', '\u{95f}'),
    ('\u{9be}', '\u{9be}'),
    ('\u{9d7}', '\u{9d7}'),
    ('\u{9dc}', '\u{9dd}'),
    ('\u{9df}', '\u{9df}'),
    ('\u{a33}', '\u{a33}'),
    ('\u{a36}', '\u{a36}'),
    ('\u{a59}', '\u{a5b}'),
    ('\u{a5e}', '\u{a5e}'),
    ('\u{b3e}', '\u{b3e}'),
    ('\u{b56}', '\u{b57}'),
    ('\u{b5c}', '\u{b5d}'),
    ('\u{bbe}', '\u{bbe}'),
    ('\u{bd7}', '\u{bd7}'),
    ('\u{c56}', '\u{c56}'),
    ('\u{cc2}', '\u{cc2}'),
    ('\u{cd5}', '\u{cd6}'),
    ('\u{d3e}', '\u{d3e}'),
    ('\u{d57}', '\u{d57}'),
    ('\u{dca}', '\u{dca}'),
    ('\u{dcf}', '\u{dcf}'),
    ('\u{ddf}', '\u{ddf}'),
    ('\u{f43}', '\u{f43}'),
    ('\u{f4d}', '\u{f4d}'),
    ('\u{f52}', '\u{f52}'),
    ('\u{f57}', '\u{f57}'),
    ('\u{f5c}', '\u{f5c}'),
    ('\u{f69}', '\u{f69}'),
    ('\u{f73}', '\u{f73}'),
    ('\u{f75}', '\u{f76}'),
    ('\u{f78}', '\u{f78}'),
    ('\u{f81}', '\u{f81}'),
    ('\u{f93}', '\u{f93}'),
    ('\u{f9d}', '\u{f9d}'),
    ('\u{fa2}', '\u{fa2}'),
    ('\u{fa7}', '\u{fa7}'),
    ('\u{fac}', '\u{fac}'),
    ('\u{fb9}', '\u{fb9}'),
    ('\u{102e}', '\u{102e}'),
    ('\u{1161}', '\u{1175}'),
    ('\u{11a8}', '\u{11c2}'),
    ('\u{1b35}', '\u{1b35}'),
    ('\u{1f71}', '\u{1f71}'),
    ('\u{1f73}', '\u{1f73}'),
    ('\u{1f75}', '\u{1f75}'),
    ('\u{1f77}', '\u{1f77}'),
    ('\u{1f79}', '\u{1f79}'),
    ('\u{1f7b}', '\u{1f7b}'),
    ('\u{1f7d}', '\u{1f7d}'),
    ('\u{1fbb}', '\u{1fbb}'),
    ('\u{1fbe}', '\u{1fbe}'),
    ('\u{1fc9}', '\u{1fc9}'),
    ('\u{1fcb}', '\u{1fcb}'),
    ('\u{1fd3}', '\u{1fd3}'),
    ('\u{1fdb}', '\u{1fdb}'),
    ('\u{1fe3}', '\u{1fe3}'),
    ('\u{1feb}', '\u{1feb}'),
    ('\u{1fee}', '\u{1fef}'),
    ('\u{1ff9}', '\u{1ff9}'),
    ('\u{1ffb}', '\u{1ffb}'),
    ('\u{1ffd}', '\u{1ffd}'),
    ('\u{2000}', '\u{2001}'),
    ('\u{2126}', '\u{2126}'),
    ('\u{212a}', '\u{212b}'),
    ('\u{2329}', '\u{232a}'),
    ('\u{2adc}', '\u{2adc}'),
    ('\u{3099}', '\u{309a}'),
    ('\u{f900}', '\u{fa0d}'),
    ('\u{fa10}', '\u{fa10}'),
    ('\u{fa12}', '\u{fa12}'),
    ('\u{fa15}', '\u{fa1e}'),
    ('\u{fa20}', '\u{fa20}'),
    ('\u{fa22}', '\u{fa22}'),
    ('\u{fa25}', '\u{fa26}'),
    ('\u{fa2a}', '\u{fa6d}'),
    ('\u{fa70}', '\u{fad9}'),
    ('\u{fb1d}', '\u{fb1d}'),
    ('\u{fb1f}', '\u{fb1f}'),
    ('\u{fb2a}', '\u{fb36}'),
    ('\u{fb38}', '\u{fb3c}'),
    ('\u{fb3e}', '\u{fb3e}'),
    ('\u{fb40}', '\u{fb41}'),
    ('\u{fb43}', '\u{fb44}'),
    ('\u{fb46}', '\u{fb4e}'),
    ('\u{110ba}', '\u{110ba}'),
    ('\u{11127}', '\u{11127}'),
    ('\u{1133e}', '\u{1133e}'),
    ('\u{11357}', '\u{11357}'),
    ('\u{113b8}', '\u{113b8}'),
    ('\u{113bb}', '\u{113bb}'),
    ('\u{113c2}', '\u{113c2}'),
    ('\u{113c5}', '\u{113c5}'),
    ('\u{113c7}', '\u{113c9}'),
    ('\u{114b0}', '\u{114b0}'),
    ('\u{114ba}', '\u{114ba}'),
    ('\u{114bd}', '\u{114bd}'),
    ('\u{115af}', '\u{115af}'),
    ('\u{11930}', '\u{11930}'),
    ('\u{1611e}', '\u{16129}'),
    ('\u{16d67}', '\u{16d68}'),
    ('\u{1d15e}', '\u{1d164}'),
    ('\u{1d1bb}', '\u{1d1c0}'),
    ('\u{2f800}', '\u{2fa1d}'),
];
