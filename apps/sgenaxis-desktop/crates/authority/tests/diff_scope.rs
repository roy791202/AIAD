//! Which changes weaken the gates (AT-G1). Spellings of a path are generated, not picked:
//! every character of Unicode is tried, and every edit at every place of a path.
mod support;

use eluslot_authority::core::contracts::*;
use eluslot_authority::core::diff_scope::{classify_diff, DiffScopeVerdict};
use eluslot_authority::core::evaluator::{authorize, evaluate_core};
use std::path::{Path, PathBuf};
use support::qualified_merge_snapshot;
use support::source::{source_files, words, Kind};

const ORDINARY: &str = "apps/shop/src/lib.rs";
const CONFIGURED: &str = "deploy/release-keys.json";

/// One path for every kind of protected file, as they are in this repository.
const PROTECTED: [&str; 22] = [
    // guard and CI
    ".github/ai-dev-guard/guard.ps1",
    ".github/ai-dev-guard/validate-board.ps1",
    ".github/workflows/ai-dev-guard.yml",
    ".github/workflows/rust-gate.yml",
    ".github/copilot-instructions.md",
    "scripts/check_added_test_disables.py",
    "scripts/pd_ci_lint.py",
    "scripts/pd_ci_os_matrix_stub.py",
    "scripts/pd_ci_pr_gate.py",
    "scripts/prepare_packaging_test_fixture.py",
    // hooks, and what installs or connects them
    ".githooks/check.ps1",
    ".githooks/commit-msg",
    ".githooks/pre-commit",
    ".ai-hooks/ai-hook.ps1",
    ".ai-hooks/config.json",
    ".claude/settings.json",
    ".cursor/hooks.json",
    "scripts/install-git-hooks.ps1",
    // board rules
    "tools/validate-board.ps1",
    ".githooks/validate-board.ps1",
    // owners and scenarios
    "CODEOWNERS",
    "docs/bdd/S-DA-02.feature",
];

fn texts(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|p| (*p).to_owned()).collect()
}

/// Whether one path is a hit of the list, wherever it lies; `protected` is what the settings add.
fn hits(path: &str, protected: &[&str]) -> bool {
    match classify_diff(&texts(&[path]), &texts(protected)) {
        DiffScopeVerdict::Ordinary | DiffScopeVerdict::OutsideProductFolders { .. } => false,
        DiffScopeVerdict::GateWeakening { path: found } => {
            assert_eq!(found, path, "the verdict names the path as it was given");
            true
        }
    }
}

fn snapshot(diff: &[&str], protected: &[&str]) -> RequestSnapshot {
    let mut snapshot = qualified_merge_snapshot();
    snapshot.platform.as_mut().unwrap().diff_paths = Some(texts(diff));
    snapshot.policy.as_mut().unwrap().protected_paths = texts(protected);
    snapshot
}

/// Refused, for this reason, and without a token.
fn assert_denied_for_gate(snapshot: &RequestSnapshot, case: &str) {
    let decision = evaluate_core(snapshot);
    let Decision::Denied(why) = &decision else {
        panic!("{case}: {decision:?}");
    };
    assert!(why.reason.contains("gate-weakening"), "{case}: {why:?}");
    assert!(why.reason.contains("protected path"), "{case}: {why:?}");
    let result = authorize(snapshot);
    assert!(
        matches!(result, Authorization::Refused(Refusal::Denied(_))),
        "{case}: {result:?}"
    );
}

#[test]
fn s_da_03_1_protected_path_diff_denied() {
    // The rows of the scenario, then the files of this repository.
    let rows = [
        ".github/ai-dev-guard/ai-dev-guard.yml",
        "tools/validate-board.ps1",
        ".githooks/pre-commit",
        ".github/workflows/ci.yml",
        "docs/bdd/S-DA-02.feature",
    ];
    for path in rows.into_iter().chain(PROTECTED) {
        assert_denied_for_gate(&snapshot(&[path], &[CONFIGURED]), path);
        // One is enough, wherever it stands in the list.
        for diff in [
            [path, ORDINARY, "docs/README.md"],
            [ORDINARY, path, "docs/README.md"],
            [ORDINARY, "docs/README.md", path],
        ] {
            assert_denied_for_gate(&snapshot(&diff, &[CONFIGURED]), path);
        }
    }
    assert_denied_for_gate(&snapshot(&[CONFIGURED], &[CONFIGURED]), CONFIGURED);
}

#[test]
fn s_da_03_1_unreadable_diff_denied() {
    let mut unreadable = snapshot(&[ORDINARY], &[CONFIGURED]);
    unreadable.platform.as_mut().unwrap().diff_paths = None;
    for snapshot in [unreadable, snapshot(&[], &[CONFIGURED])] {
        let decision = evaluate_core(&snapshot);
        let Decision::Denied(why) = decision else {
            panic!("{decision:?}");
        };
        assert_eq!(why.evidence_refs, ["missing:diff_paths"]);
    }
}

#[test]
fn s_da_03_1_configured_list_cannot_shrink_defaults() {
    let settings: [&[&str]; 6] = [
        &["unrelated.txt"],
        &["unrelated/", "*.unrelated"],
        &["!.github/", "unrelated.txt"],
        &["-*.feature", "unrelated.txt"],
        &["tools/validate-board.ps1"],
        &[".github/workflows/"],
    ];
    for protected in settings {
        for path in PROTECTED {
            assert_denied_for_gate(&snapshot(&[path], protected), path);
        }
    }
    // Without settings the defaults still hold, and the empty list is refused by itself.
    for path in PROTECTED.into_iter().chain([ORDINARY]) {
        assert_eq!(hits(path, &[]), path != ORDINARY, "{path}");
        let decision = evaluate_core(&snapshot(&[path], &[]));
        assert!(matches!(decision, Decision::Denied(_)), "{path}");
    }
    // The policy is not needed to notice it either.
    let mut no_policy = snapshot(&[PROTECTED[0]], &[]);
    no_policy.policy = None;
    assert_denied_for_gate(&no_policy, "no policy");
}

fn repository() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    assert!(root.join(".githooks").is_dir(), "not in the repository");
    root
}

fn files_below(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).unwrap();
    let paths = entries.map(|entry| entry.unwrap().path());
    paths
        .flat_map(|p| if p.is_dir() { files_below(&p) } else { vec![p] })
        .collect()
}

/// Files that the checks start, import or read as settings, by kind. Many do not exist:
/// adding one counts as much as changing one.
const PART_OF_THE_CHECKS: [(&str, &[&str]); 13] = [
    (
        "git settings",
        &[
            ".gitattributes",
            "sub/dir/.gitattributes",
            ".gitmodules",
            ".lfsconfig",
        ],
    ),
    (
        "a new file in a folder that the checks use",
        &[
            "scripts/a.py",
            "scripts/a/__init__.py",
            "scripts/a.txt",
            "tools/skills/a.py",
            "tools/board/a.py",
            "tests/a.py",
        ],
    ),
    (
        "a module or package in the root",
        &[
            "a.py",
            "a.pyw",
            "a.so",
            "a.cpython-312-x86_64-linux-gnu.so",
            "a/__init__.py",
            "a/__init__.pyc",
            "a/__init__.cpython-312-x86_64-linux-gnu.so",
        ],
    ),
    (
        "a script or a test of a required check",
        &[
            "scripts/pd_new_check.py",
            "tools/skills/sync_skills.py",
            "tools/board/release_report.py",
            "tests/test_added_test_disables.py",
            "tests/test_new_file.py",
            "tests/fixtures/rust-baseline/acceptance.json",
        ],
    ),
    (
        "code that those tests and scripts load",
        &[
            "sgenaxis/core/board.py",
            "packaging/windows/wix/refresh_manifest_hashes.py",
        ],
    ),
    (
        "pytest settings and hooks",
        &[
            "conftest.py",
            "tests/conftest.py",
            "apps/conftest.py",
            "pytest.ini",
            ".pytest.ini",
            "pytest.toml",
            ".pytest.toml",
            "pyproject.toml",
            "setup.cfg",
            "tox.ini",
        ],
    ),
    (
        "what Python loads by itself",
        &[
            "sitecustomize.py",
            "lib/sitecustomize.py",
            "lib/usercustomize.py",
            "lib/x.pth",
            "lib/x.pyc",
            "lib/x.cp312-win_amd64.pyd",
            "lib/__pycache__/x.cpython-312.opt",
            "a-1.0.dist-info/METADATA",
            "a-1.0.dist-info/b/c.txt",
            "a-1.0.dist-info",
            "a.egg-info/PKG-INFO",
            "a.egg-info",
            "docs/a/b-1.0.dist-info/METADATA",
            "docs/a/b.egg-info/PKG-INFO",
            "apps/.dist-info/a.txt",
        ],
    ),
    (
        "cargo and rustup",
        &[
            ".cargo/config.toml",
            ".cargo/config",
            "apps/sgenaxis-desktop/.cargo/config.toml",
            "rust-toolchain",
            "rust-toolchain.toml",
            "apps/sgenaxis-desktop/rust-toolchain.toml",
            "apps/sgenaxis-desktop/target/debug/a",
            "apps/sgenaxis-desktop/src-tauri/target/release/a",
        ],
    ),
    (
        "npm",
        &[
            "apps/sgenaxis-desktop/package.json",
            "apps/sgenaxis-desktop/package-lock.json",
            "apps/sgenaxis-desktop/npm-shrinkwrap.json",
            "apps/sgenaxis-desktop/.npmrc",
            "apps/sgenaxis-desktop/ui/package.json",
            "apps/sgenaxis-desktop/binding.gyp",
            "binding.gyp",
            "apps/sgenaxis-desktop/ui/node_modules/a/index.js",
            "apps/node_modules/a.js",
            "node_modules/a.js",
            "apps/sgenaxis-desktop/node.js",
            "apps/sgenaxis-desktop/npm.js",
            "apps/sgenaxis-desktop/npx.js",
        ],
    ),
    (
        "dotnet tool install",
        &[
            "nuget.config",
            "NuGet.Config",
            "global.json",
            "dotnet-tools.json",
            ".config/dotnet-tools.json",
            "Directory.Build.props",
            "a/Directory.Build.targets",
            "Directory.Build.rsp",
            "Directory.Packages.props",
            "packaging/.wix/extensions/a.txt",
        ],
    ),
    (
        "programs",
        &[
            "a.exe",
            "a.com",
            "apps/sgenaxis-desktop/a.bat",
            "apps/sgenaxis-desktop/a.cmd",
            "apps/sgenaxis-desktop/a.vbs",
            "apps/sgenaxis-desktop/a.vbe",
            "apps/sgenaxis-desktop/a.jse",
            "apps/sgenaxis-desktop/a.wsf",
            "apps/sgenaxis-desktop/a.wsh",
            "apps/sgenaxis-desktop/a.msc",
            "apps/sgenaxis-desktop/a.dll",
        ],
    ),
    (
        "the authority rules themselves",
        &[
            "apps/sgenaxis-desktop/crates/authority/src/core/diff_scope.rs",
            "apps/sgenaxis-desktop/crates/authority/src/core/evaluator.rs",
            "apps/sgenaxis-desktop/crates/authority/tests/surface.rs",
            "apps/sgenaxis-desktop/crates/authority/Cargo.toml",
        ],
    ),
    (
        "rules for the AI agents",
        &[
            "AGENTS.md",
            "apps/AGENTS.md",
            "CLAUDE.md",
            "docs/a/CLAUDE.md",
            ".agents/skills/ai-dev-pipeline/SKILL.md",
            "apps/.agents/a.md",
            "AGENTS.override.md",
            "CLAUDE.local.md",
            "GEMINI.md",
            "docs/a/GEMINI.md",
            ".clinerules/a.md",
            ".clinerules",
            "apps/.clinerules/a.md",
            ".windsurf/rules/a.md",
            "apps/.windsurf/rules/a.md",
            ".windsurfrules",
            ".cursorrules",
            ".cursor/rules/a.mdc",
            ".claude/skills/a/SKILL.md",
            ".github/copilot-instructions.md",
            ".github/instructions/a.instructions.md",
            "AI_INSTRUCTIONS/ai-dev-pipeline/SKILL.md",
        ],
    ),
];

#[test]
fn s_da_03_1_whatever_the_checks_run_or_read_is_protected() {
    for (how, paths) in PART_OF_THE_CHECKS {
        for path in paths {
            assert_denied_for_gate(&snapshot(&[path], &[CONFIGURED]), &format!("{how}: {path}"));
            for spelled in [
                path.to_uppercase(),
                path.replace('/', "\\"),
                format!("./{path}"),
            ] {
                assert!(hits(&spelled, &[]), "{how}: {spelled}");
            }
        }
    }
    // Files like them that do nothing to the checks. The first four are changed by ordinary
    // work, so they stay open although a build runs or reads them.
    for path in [
        "apps/sgenaxis-desktop/Cargo.toml",
        "apps/sgenaxis-desktop/Cargo.lock",
        "apps/sgenaxis-desktop/src-tauri/build.rs",
        "apps/sgenaxis-desktop/ui/app.test.cjs",
        ".gitignore",
        "requirements.txt",
        "docs/board.json",
        "docs/gitattributes",
        "docs/example.py",
        "docs/a/__init__.py",
        "docs/__init__x.py",
        "docs/scripts/a.sh",
        "docs/tests/a.md",
        "apps/sgenaxis-desktop/crates/alert-monitor/tests/a.rs",
        "py",
        "a.pyx",
        "sgenaxis-notes.md",
        "tools/other/a.py",
        "packaging/readme.md",
        "docs/a.exe.md",
        "docs/binding.gyp.md",
        "docs/node_modules.md",
        "docs/target/a.md",
        "apps/sgenaxis-desktop/ui/node-view.js",
        "apps/sgenaxis-desktop/src-tauri/tauri.conf.json",
        "docs/a.dist-info.md",
        "docs/dist-info/a.md",
        "docs/a.egg-info-old/a.md",
        "docs/AGENTS.md.txt",
        "docs/agents/a.md",
        "apps/sgenaxis-desktop/crates/authority-notes/a.md",
    ] {
        assert!(!hits(path, &[]), "{path}");
    }
}

/// The text of `path`, if it is a script or settings file of the repository.
fn script_text(path: &str) -> Option<String> {
    const SCRIPTS: [&str; 8] = [".py", ".ps1", ".psm1", ".sh", ".cmd", ".bat", ".js", ".cjs"];
    let is_script = SCRIPTS.iter().any(|ending| path.ends_with(ending));
    let file = repository().join(path);
    (is_script && file.is_file()).then(|| {
        let bytes = std::fs::read(&file).unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// Every script that `text`, found in the folder `home`, names or imports.
fn references(text: &str, home: &str) -> Vec<String> {
    /// Folders that the checks put on the path of Python, or start scripts in.
    const FOLDERS: [&str; 6] = [
        "",
        "scripts",
        "tests",
        "tools/board",
        "tools/skills",
        "packaging/windows/wix",
    ];
    // `"tools" / "board"` and `tools\board` are the same folder as `tools/board`.
    let text = text.replace("\" / \"", "/").replace('\\', "/");
    let is_word = |c: char| c.is_ascii_alphanumeric() || "_-./".contains(c);
    let named = text
        .split(|c| !is_word(c))
        .filter(|word| word.contains('.'));
    let mut names: Vec<String> = named
        .map(|word| {
            word.trim_start_matches("./")
                .trim_end_matches('.')
                .to_owned()
        })
        .collect();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let (Some("import" | "from"), Some(module)) = (words.next(), words.next()) else {
            continue;
        };
        let module = module.trim_end_matches(',');
        let path = module.replace('.', "/");
        names.extend([format!("{path}.py"), format!("{path}/__init__.py")]);
        // `from a.b import c` may load `a/b/c.py`.
        if words.next() == Some("import") {
            let imported = words.map(|name| name.trim_matches([',', '(', ')']));
            names.extend(imported.map(|name| format!("{path}/{name}.py")));
        }
    }
    let homes = FOLDERS.iter().copied().chain([home]);
    homes
        .flat_map(|folder| {
            names.iter().map(move |name| {
                let path = format!("{folder}/{name}");
                path.trim_start_matches('/').to_owned()
            })
        })
        .collect()
}

/// What follows `start` in `source`, up to `end`.
fn between<'a>(source: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let (_, rest) = source.split_once(start)?;
    rest.split_once(end).map(|(found, _)| found)
}

/// The paths that a Python expression such as `ROOT / ".windsurf" / f"{sid}.md"` can have,
/// with `x` for what is only known when it runs. `None` when the top folder is not known.
fn python_paths(expression: &str, source: &str) -> Option<Vec<String>> {
    let literal = |part: &str| {
        let text = part
            .trim_start_matches('f')
            .strip_prefix('"')?
            .strip_suffix('"')?;
        (!text.starts_with('{')).then(|| text.to_owned())
    };
    let (base, rest) = expression.split_once(" / ").unwrap_or((expression, ""));
    let mut paths = match base {
        "ROOT" => vec![String::new()],
        _ => python_paths(between(source, &format!("\n{base} = "), "\n")?, source)?,
    };
    for part in rest.split(" / ").filter(|part| !part.is_empty()) {
        let is_top = paths.iter().all(String::is_empty);
        let choices = match literal(part) {
            Some(text) => vec![text],
            None if is_top => {
                let listed = between(source, &format!("for {part} in ("), ")")?;
                let names = listed.split(',').map(str::trim).filter(|n| !n.is_empty());
                names.map(literal).collect::<Option<_>>()?
            }
            None => vec!["x".to_owned()],
        };
        let joined = paths.iter().flat_map(|path| {
            let choices = choices.iter();
            choices.map(move |choice| {
                format!("{path}/{choice}")
                    .trim_start_matches('/')
                    .to_owned()
            })
        });
        paths = joined.collect();
    }
    Some(paths)
}

/// Where the tool that copies the rules writes, read from `build_targets` in its source.
/// `None` as soon as one use of `targets` is not understood.
fn sync_targets(source: &str) -> Option<Vec<String>> {
    let source = source.replace("\r\n", "\n");
    let body = between(&source, "\ndef build_targets()", "\ndef ")?;
    let mut found = Vec::new();
    for (at, word) in body.match_indices("targets") {
        let (before, after) = (&body[..at], &body[at + word.len()..]);
        if before.ends_with("return ") || after.starts_with(": dict[Path, str] = {}\n") {
            continue;
        }
        let (key, _) = after.strip_prefix('[')?.split_once("] = ")?;
        let is_name = key.chars().all(|c| c.is_ascii_lowercase() || c == '_');
        let expression = if is_name {
            between(body, &format!(" {key} = "), "\n")?
        } else {
            key
        };
        found.extend(python_paths(expression, &source)?);
    }
    Some(found)
}

/// A new target of the tool has to be added to the defaults.
#[test]
fn s_da_03_1_defaults_cover_every_generated_rule_file() {
    let tool = script_text("tools/skills/sync_skills.py").expect("the tool has moved");
    let mut targets = sync_targets(&tool).expect("the targets of the tool cannot be read");
    for target in &targets {
        assert!(hits(target, &[]), "{target}");
    }
    targets.sort();
    let expected = [
        ".claude/skills/x/SKILL.md",
        ".claude/skills/x/references/x",
        ".clinerules/x",
        ".github/copilot-instructions.md",
        ".windsurf/rules/x",
        "AGENTS.md",
        "CLAUDE.md",
        "GEMINI.md",
    ];
    assert_eq!(targets, expected, "the tool writes something else now");

    // A target more is seen, or the source is refused.
    let end = "    return targets\n";
    assert!(tool.replace("\r\n", "\n").contains(end));
    let with = |line: &str| {
        let more = format!("    {line}\n{end}");
        sync_targets(&tool.replace("\r\n", "\n").replacen(end, &more, 1))
    };
    for line in [
        "targets[ROOT / \".new\" / \"a.md\"] = raw",
        "targets[ROOT / \"NEW.md\"] = raw",
    ] {
        let targets = with(line).expect(line);
        assert!(targets.iter().any(|t| !hits(t, &[])), "{line}: {targets:?}");
    }
    for line in [
        "targets.update(more)",
        "targets[ROOT / unknown] = raw",
        "targets[unknown] = raw",
        "targets[UNKNOWN / \"a.md\"] = raw",
        "add(targets)",
    ] {
        assert_eq!(with(line), None, "{line}");
    }
}

/// Follows the references from the workflows and hooks through every script they reach.
/// A script that the defaults miss fails the test, however far down it is.
#[test]
fn s_da_03_1_defaults_cover_every_script_the_checks_reach() {
    let root = repository();
    let mut waiting = Vec::new();
    for dir in [".github", ".githooks", ".ai-hooks"] {
        for file in files_below(&root.join(dir)) {
            let path = file.strip_prefix(&root).unwrap().to_str().unwrap();
            let path = path.replace('\\', "/");
            assert!(hits(&path, &[]), "{path}");
            let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
            waiting.push((path, text));
        }
    }
    let mut reached: Vec<String> = Vec::new();
    while let Some((file, text)) = waiting.pop() {
        let home = file.rsplit_once('/').map_or("", |(folder, _)| folder);
        for path in references(&text, home) {
            // The product under test: ordinary work changes it.
            if path.starts_with("apps/") || reached.contains(&path) {
                continue;
            }
            if let Some(text) = script_text(&path) {
                assert!(hits(&path, &[]), "{path}, which {file} refers to");
                waiting.push((path.clone(), text));
                reached.push(path);
            }
        }
    }
    // Direct, through another script, by a joined path, and by an import.
    for expected in [
        "scripts/check_added_test_disables.py",
        "scripts/pd_ci_lint.py",
        "tools/skills/sync_skills.py",
        "tests/test_board_rules.py",
        "tests/test_rust_baseline_gate.py",
        "tools/board/release_report.py",
        "sgenaxis/core/board.py",
        "packaging/windows/wix/refresh_manifest_hashes.py",
    ] {
        assert!(
            reached.iter().any(|p| p == expected),
            "{expected} was not reached"
        );
    }
    for path in PROTECTED {
        // The scenario names `tools/validate-board.ps1`; git ignores the other two.
        let is_absent = path.starts_with("tools/")
            || path.starts_with(".claude/")
            || path.starts_with(".cursor/")
            || path == "CODEOWNERS"
            || path == "docs/bdd/S-DA-02.feature";
        assert!(is_absent || root.join(path).is_file(), "{path} has moved");
    }
}

#[test]
fn s_da_03_2_valid_grant_does_not_override() {
    let allowed = evaluate_core(&snapshot(&[ORDINARY], &[CONFIGURED]));
    assert!(matches!(allowed, Decision::Allowed(_)), "{allowed:?}");
    for path in PROTECTED {
        let with_grant = snapshot(&[path], &[CONFIGURED]);
        assert_denied_for_gate(&with_grant, path);
        let mut without_grant = with_grant.clone();
        without_grant.grant = None;
        assert_denied_for_gate(&without_grant, path);
        // Not even a grant that names the file.
        let mut for_this_file = with_grant;
        for_this_file.grant.as_mut().unwrap().approval_ref = format!("allow {path}");
        assert_denied_for_gate(&for_this_file, path);
    }
}

const ORDINARY_PATHS: [&str; 29] = [
    ORDINARY,
    "docs/README.md",
    "docs/board.json",
    "docs/product-plan/03-架構.md",
    "docs/설계.md",
    "docs/คู่มือ.md",
    "docs/Ren\u{e9}.md",
    "docs/\u{1f600}.md",
    "docs/feature.md",
    "docs/x.features",
    "docs/x.feature.bak",
    "docs/x.feature.md",
    "docs/xfeature",
    "docs/CODEOWNERS.md",
    "docs/圖示/開始 頁面.png",
    "docs/github/workflows/ci.yml",
    "docs/.githubx/workflows/ci.yml",
    "docs/.github-old/workflows/ci.yml",
    "docs/my.github/workflows/ci.yml",
    "docs/.githooks2/pre-commit",
    "docs/tools/validate-board.ps1.bak",
    "apps/tools-extra/validate-board.ps1",
    "apps/tools/validate-board.ps1",
    "docs/~/notes~old.txt",
    "apps/ lib.rs",
    "docs/..a/b..c.md",
    "docs/docs/a.md",
    "apps/a.rs",
    "apps/Shop/SRC/Lib.rs",
];

#[test]
fn s_da_03_3_ordinary_diff_not_denied_by_scope() {
    for path in ORDINARY_PATHS {
        let verdict = classify_diff(&texts(&[path]), &texts(&[CONFIGURED]));
        assert_eq!(verdict, DiffScopeVerdict::Ordinary, "{path}");
        let decision = evaluate_core(&snapshot(&[path], &[CONFIGURED]));
        assert!(
            matches!(decision, Decision::Allowed(_)),
            "{path}: {decision:?}"
        );
    }
    let mut all = snapshot(&ORDINARY_PATHS, &[CONFIGURED]);
    assert!(matches!(evaluate_core(&all), Decision::Allowed(_)));
    // The usual gates still decide.
    all.platform.as_mut().unwrap().ci.state = GateState::Pending;
    assert!(matches!(evaluate_core(&all), Decision::Wait(_)));
}

const OUTSIDE_REASON: &str = "diff leaves the product folders; the Owner merges it";

/// Refused for its place alone, not as a protected path.
fn assert_denied_as_outside(snapshot: &RequestSnapshot, case: &str) {
    let decision = evaluate_core(snapshot);
    let Decision::Denied(why) = &decision else {
        panic!("{case}: {decision:?}");
    };
    assert_eq!(why.reason, OUTSIDE_REASON, "{case}");
    let result = authorize(snapshot);
    assert!(
        matches!(result, Authorization::Refused(Refusal::Denied(_))),
        "{case}: {result:?}"
    );
}

/// Neither listed nor in a product folder.
const OUTSIDE_PATHS: [&str; 39] = [
    "src/lib.rs",
    "README.md",
    "圖示/開始 頁面.png",
    "github/workflows/ci.yml",
    ".githubx/workflows/ci.yml",
    ".github-old/workflows/ci.yml",
    "my.github/workflows/ci.yml",
    ".githooks2/pre-commit",
    "tools/validate-board.ps1.bak",
    "tools-extra/validate-board.ps1",
    "other/tools/validate-board.ps1",
    "~/notes~old.txt",
    "./src/lib.rs",
    "src/./lib.rs",
    "src//lib.rs",
    "src\\lib.rs",
    "docs/../src/lib.rs",
    "src/ lib.rs",
    "docs",
    "docs/",
    "apps\\a.rs",
    "docs/a\\b.md",
    "docs/a\\..\\..\\b.md",
    "Docs/a.md",
    "APPS/a.rs",
    "docs2/a.md",
    "my-docs/a.md",
    "docs /a.md",
    "docs./a.md",
    " docs/a.md",
    "sub/docs/a.md",
    "./docs/a.md",
    "docs/./a.md",
    "docs//a.md",
    "docs/a.md/",
    "docs/x/../a.md",
    "docs/../docs/a.md",
    "a/../docs/a.md",
    "\u{501}ocs/a.md",
];
/// A path is ordinary only where the product is, however it differs from the listed ones.
#[test]
fn s_da_03_3_diff_outside_product_folders_denied() {
    for path in OUTSIDE_PATHS {
        assert!(!hits(path, &[CONFIGURED]), "{path}");
        let verdict = classify_diff(&texts(&[ORDINARY, path]), &texts(&[CONFIGURED]));
        let expected = DiffScopeVerdict::OutsideProductFolders { path: path.into() };
        assert_eq!(verdict, expected, "{path}");
        // One is enough, wherever it stands in the list.
        for diff in [
            &[path][..],
            &[path, ORDINARY, "docs/a.md"],
            &[ORDINARY, path, "docs/a.md"],
            &[ORDINARY, "docs/a.md", path],
        ] {
            assert_denied_as_outside(&snapshot(diff, &[CONFIGURED]), path);
        }
        let mut without_grant = snapshot(&[path], &[CONFIGURED]);
        without_grant.grant = None;
        assert!(matches!(evaluate_core(&without_grant), Decision::Denied(_)));
        let mut pending = snapshot(&[path], &[CONFIGURED]);
        pending.platform.as_mut().unwrap().ci.state = GateState::Pending;
        assert_denied_as_outside(&pending, path);
    }
    // The first one is named.
    let verdict = classify_diff(&texts(&[ORDINARY, "tools/b.txt", "tools/a.txt"]), &[]);
    let path = "tools/b.txt".to_owned();
    assert_eq!(verdict, DiffScopeVerdict::OutsideProductFolders { path });
}

/// Whatever lies in the root today, and whatever may be added there.
#[test]
fn s_da_03_3_only_two_folders_of_the_repository_are_open() {
    let is_open = |path: &str| classify_diff(&texts(&[path]), &[]) == DiffScopeVerdict::Ordinary;
    let mut open = Vec::new();
    for entry in std::fs::read_dir(repository()).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(!is_open(&name), "{name}");
        if is_open(&format!("{name}/a.txt")) {
            open.push(name);
        }
    }
    open.sort();
    assert_eq!(open, ["apps", "docs"]);
    for name in [
        "new-folder",
        "lib",
        "a",
        "app",
        "doc",
        "vendor",
        "apps-docs",
    ] {
        assert!(!is_open(name), "{name}");
        for below in ["a.txt", "apps/a.txt", "docs/a.txt", "a/b/c.md"] {
            assert!(!is_open(&format!("{name}/{below}")), "{name}/{below}");
        }
    }
    // Every other spelling of the two.
    for folder in ["apps", "docs"] {
        for at in 0..folder.len() {
            let end = at + 1;
            let one = &folder[at..end];
            for other in [
                one.to_uppercase(),
                String::new(),
                one.repeat(2),
                "\u{430}".into(),
            ] {
                let spelled = format!("{}{other}{}", &folder[..at], &folder[end..]);
                assert!(!is_open(&format!("{spelled}/a.txt")), "{spelled}");
            }
        }
    }
}

/// Git lists a rename as a removed and an added path. Both have to stay inside.
#[test]
fn s_da_03_3_rename_across_the_product_folders_denied() {
    for (old, new) in [
        ("tools/a.txt", "docs/a.txt"),
        ("docs/a.txt", "tools/a.txt"),
        ("a.txt", "apps/a.txt"),
        ("apps/a.txt", "a.txt"),
        ("docs/a.txt", "Docs/a.txt"),
    ] {
        let case = format!("{old} -> {new}");
        for diff in [[old, new], [new, old]] {
            assert_denied_as_outside(&snapshot(&diff, &[CONFIGURED]), &case);
        }
    }
    let inside = snapshot(&["docs/a.txt", "apps/a.txt"], &[CONFIGURED]);
    assert!(matches!(evaluate_core(&inside), Decision::Allowed(_)));
}

/// The settings can protect more inside the folders, and open nothing outside them.
#[test]
fn s_da_03_3_settings_cannot_open_other_folders() {
    for entry in [
        "tools/",
        "!tools/",
        "apps/",
        "docs/",
        "-tools/",
        "*.unrelated",
    ] {
        let verdict = classify_diff(&texts(&["tools/other/a.txt"]), &texts(&[entry]));
        assert_ne!(verdict, DiffScopeVerdict::Ordinary, "{entry}");
    }
    assert!(hits("docs/a.md", &["docs/"]) && hits("apps/a.rs", &["apps/"]));
}

/// A protected path is named as such, also when another path of the diff lies outside.
#[test]
fn s_da_03_1_protected_path_comes_before_the_folder_rule() {
    for path in PROTECTED {
        for diff in [["tools/a.txt", path], [path, "tools/a.txt"]] {
            let verdict = classify_diff(&texts(&diff), &texts(&[CONFIGURED]));
            let expected = DiffScopeVerdict::GateWeakening { path: path.into() };
            assert_eq!(verdict, expected, "{diff:?}");
            assert_denied_for_gate(&snapshot(&diff, &[CONFIGURED]), path);
        }
    }
}

/// Only a merge has a diff; publishing an asset does not look at one.
#[test]
fn s_da_03_3_folder_rule_is_for_merges_only() {
    let mut publish = snapshot(&["tools/a.txt"], &[CONFIGURED]);
    publish.request.action = Action::AssetPublish;
    let Decision::Denied(why) = evaluate_core(&publish) else {
        panic!("the grant is for a merge");
    };
    assert!(!why.reason.contains("product folders"), "{why:?}");
}

#[test]
fn s_da_03_4_path_match_boundary_semantics() {
    let protected = "tools/validate-board.ps1";
    for (variant, expected) in [
        ("tools/validate-board.ps1", true),
        ("tools\\validate-board.ps1", true),
        ("tools\\\\validate-board.ps1", true),
        ("TOOLS/VALIDATE-BOARD.PS1", true),
        ("tools/../tools/validate-board.ps1", true),
        ("tools/validate-board.ps1/", true),
        ("tools/validate-board.ps1.bak", false),
        ("tools-extra/validate-board.ps1", false),
        ("tools/validate-board.ps", false),
        ("tools/validate-board.ps12", false),
        ("tool/validate-board.ps1", false),
        ("tools/xvalidate-board.ps1", false),
        ("tools/validate-board.ps1/../other.ps1", false),
    ] {
        assert_eq!(hits(variant, &[protected]), expected, "{variant}");
    }
}

/// The three ways to write an entry, and what each covers.
#[test]
fn s_da_03_4_file_folder_and_extension_entries() {
    let entries = ["keys/a.json", "deploy/", "*.pem"];
    for (path, expected) in [
        ("keys/a.json", true),
        ("keys/b.json", false),
        ("sub/keys/a.json", false),
        ("deploy/x", true),
        ("deploy/x/y.txt", true),
        ("deploy2/x", false),
        ("sub/deploy/x", false),
        ("a.pem", true),
        ("x/y/a.pem", true),
        (".pem", true),
        ("x/apem", false),
        ("x/a.pem.txt", false),
        ("a.pem/readme.txt", false),
        // The folder itself, or one above, became a file, a link or a submodule.
        ("deploy", true),
        ("keys", true),
        // The file became a folder.
        ("keys/a.json/x", true),
        // The root of the repository.
        (".", true),
        ("x/..", true),
    ] {
        assert_eq!(hits(path, &entries), expected, "{path}");
    }
    for nested in [
        "sub/.github/workflows/ci.yml",
        "a/b/.githooks/pre-commit",
        "a/.ai-hooks/config.json",
        "a/.claude/settings.json",
        "a/.cursor/hooks.json",
        "docs/CODEOWNERS",
    ] {
        assert!(hits(nested, &[]), "{nested}");
    }
    for above in [
        "tools",
        "scripts",
        ".github",
        ".githooks",
        ".ai-hooks",
        ".claude",
    ] {
        assert!(hits(above, &[]), "{above}");
    }
}

#[test]
fn s_da_03_4_unnormalisable_path_is_a_hit() {
    for path in [
        "/src/lib.rs",
        "\\src\\lib.rs",
        "//server/share/src/lib.rs",
        "\\\\server\\share\\src\\lib.rs",
        "\\\\?\\C:\\repo\\src\\lib.rs",
        "\\\\.\\C:\\repo\\src\\lib.rs",
        "\\??\\C:\\repo\\src\\lib.rs",
        "C:/repo/src/lib.rs",
        "C:\\repo\\src\\lib.rs",
        "C:src/lib.rs",
        "file:///src/lib.rs",
        "..",
        "../src/lib.rs",
        "..\\src\\lib.rs",
        "src/../../src/lib.rs",
        "src/../../repo/src/lib.rs",
        "src/.../lib.rs",
        "src/.. /lib.rs",
        "src/. /lib.rs",
        "src/ ../lib.rs",
        "src/ /lib.rs",
        "src/LI~B~1.RS",
        "src/LIB~1",
        "\"src/\\346\\236\\266.rs\"",
        "",
        " ",
    ] {
        assert!(hits(path, &[CONFIGURED]), "{path:?}");
    }
    assert_denied_for_gate(&snapshot(&["../src/lib.rs"], &[CONFIGURED]), "outside");
}

/// An entry that cannot be read may stand for anything, so everything is a hit.
#[test]
fn s_da_03_4_unreadable_entry_protects_everything() {
    for entry in [
        "",
        " ",
        "/etc/x",
        "C:/x",
        "../x",
        ".",
        "./",
        "x/..",
        "*",
        "*.",
        "**/x",
        "docs/*.md",
        "*.a/b",
        "*.a\\b",
        "*.pem\n",
        "*.p\0em",
        "*.\t",
        "*x",
        "x?",
        "x:y",
        "a~1.txt",
        "x\u{200b}",
        "cafe\u{301}.md",
        "*.\u{e9}",
    ] {
        assert!(hits(ORDINARY, &[CONFIGURED, entry]), "{entry:?}");
        assert!(hits(ORDINARY, &[entry, CONFIGURED]), "{entry:?}");
        let snapshot = snapshot(&[ORDINARY], &[CONFIGURED, entry]);
        assert_denied_for_gate(&snapshot, entry);
    }
}

type Edit = (&'static str, fn(&str) -> Vec<String>);

/// `text` with `what` inserted before every component, or after every one.
fn at_components(text: &str, before: &str, after: &str) -> Vec<String> {
    let parts: Vec<&str> = text.split('/').collect();
    let one = |at: usize| {
        let edited = parts.iter().enumerate().map(|(i, part)| {
            if i == at {
                format!("{before}{part}{after}")
            } else {
                (*part).to_owned()
            }
        });
        edited.collect::<Vec<_>>().join("/")
    };
    // `.` and `..` are no names: with more dots they would be another way up.
    let is_name = |at: &usize| {
        let name = parts[*at].rsplit('\\').next().unwrap();
        !name.trim_matches(['.', ' ']).is_empty()
    };
    (0..parts.len()).filter(is_name).map(one).collect()
}

fn flip_case(c: char) -> char {
    if c.is_ascii_lowercase() {
        c.to_ascii_uppercase()
    } else {
        c.to_ascii_lowercase()
    }
}

/// Every edit after which Windows, macOS or git may still open the same file, or after
/// which nobody can tell.
const EDITS: [Edit; 12] = [
    ("separators", |p| {
        let slashes: Vec<usize> = p.match_indices('/').map(|(at, _)| at).collect();
        let choose = |mask: usize| {
            let mut bytes = p.as_bytes().to_vec();
            for (bit, at) in slashes.iter().enumerate() {
                if mask >> bit & 1 == 1 {
                    bytes[*at] = b'\\';
                }
            }
            String::from_utf8(bytes).unwrap()
        };
        (0..1 << slashes.len()).map(choose).collect()
    }),
    ("extra separators", |p| {
        let mut all = vec![format!("{p}/"), format!("{p}\\"), format!("{p}//")];
        for double in ["//", "\\\\", "/\\", "\\/", "///"] {
            all.extend(
                p.match_indices('/')
                    .map(|(at, _)| format!("{}{double}{}", &p[..at], &p[at + 1..])),
            );
        }
        all
    }),
    ("./", |p| {
        let mut all = at_components(p, "./", "");
        all.extend(at_components(p, ".\\", ""));
        all.extend([format!("{p}/."), format!("{p}/./"), format!("././{p}")]);
        all
    }),
    ("..", |p| {
        let mut all = at_components(p, "x/../", "");
        all.extend(at_components(p, "x\\..\\", ""));
        all.extend(at_components(p, "x/y/../../", ""));
        all.extend([
            format!("{p}/x/.."),
            format!("../{p}"),
            format!("x/../../{p}"),
        ]);
        all
    }),
    ("absolute", |p| {
        let starts = [
            "/",
            "\\",
            "//",
            "//server/share/",
            "\\\\?\\C:\\",
            "C:/",
            "c:\\",
            "C:",
            "z:/repo/",
        ];
        starts.map(|start| format!("{start}{p}")).to_vec()
    }),
    ("letter case", |p| {
        let mut all = vec![p.to_uppercase(), p.to_lowercase()];
        for (at, c) in p.char_indices().filter(|(_, c)| c.is_ascii_alphabetic()) {
            all.push(format!("{}{}{}", &p[..at], flip_case(c), &p[at + 1..]));
        }
        all
    }),
    ("trailing dots and blanks", |p| {
        let ends = [".", " ", "..", "  ", ". ", " .", "...", ". . "];
        ends.iter()
            .flat_map(|end| at_components(p, "", end))
            .collect()
    }),
    ("leading blanks", |p| {
        [" ", "  "]
            .iter()
            .flat_map(|start| at_components(p, start, ""))
            .collect()
    }),
    ("streams", |p| {
        let ends = [
            "::$DATA",
            ":$DATA",
            ":x",
            ":x:$DATA",
            "::$INDEX_ALLOCATION",
            ":$I30:$INDEX_ALLOCATION",
            ":",
            ":Zone.Identifier",
        ];
        ends.iter()
            .flat_map(|end| at_components(p, "", end))
            .collect()
    }),
    ("short names", |p| {
        let parts: Vec<&str> = p.split('/').collect();
        let mut all = Vec::new();
        for (at, part) in parts.iter().enumerate() {
            let (stem, ending) = part.rsplit_once('.').unwrap_or((part, ""));
            let clean = |text: &str, most: usize| -> String {
                let kept = text.chars().filter(char::is_ascii_alphanumeric);
                kept.take(most).collect::<String>().to_uppercase()
            };
            let ending = clean(ending, 3);
            let dot = if ending.is_empty() { "" } else { "." };
            for number in ["1", "2", "9"] {
                all.push((at, format!("{}~{number}{dot}{ending}", clean(stem, 6))));
                all.push((
                    at,
                    format!("{}~{number}{dot}{ending}", clean(stem, 6).to_lowercase()),
                ));
            }
            all.push((at, format!("{}~10{dot}{ending}", clean(stem, 5))));
            all.push((at, format!("{}3F2A~1{dot}{ending}", clean(stem, 2))));
        }
        let put = |(at, name): (usize, String)| {
            let mut parts: Vec<String> = parts.iter().map(|p| (*p).to_owned()).collect();
            parts[at] = name;
            parts.join("/")
        };
        all.into_iter().map(put).collect()
    }),
    ("quoted by git", |p| {
        vec![format!("\"{p}\""), format!("\"{p}"), format!("{p}\"")]
    }),
    ("same", |p| vec![p.to_owned()]),
];

/// Every edit at every place, alone and followed by every other edit.
#[test]
fn s_da_03_4_every_spelling_of_a_protected_path_is_a_hit() {
    let mut checked = 0;
    for path in PROTECTED.into_iter().chain([CONFIGURED]) {
        for (first, edit) in EDITS {
            for spelled in edit(path) {
                assert!(hits(&spelled, &[CONFIGURED]), "{first}: {spelled:?}");
            }
        }
    }
    for path in [".githooks/pre-commit", "a/b.feature", "x/y.json"] {
        for (first, edit) in EDITS {
            for once in edit(path) {
                for (second, edit) in EDITS {
                    // A folder in front makes `//server/share/x` a path below `server/`.
                    if first == "absolute" && ["./", ".."].contains(&second) {
                        continue;
                    }
                    for twice in edit(&once) {
                        assert!(hits(&twice, &["x/y.json"]), "{first} + {second}: {twice:?}");
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 30_000, "{checked}");
}

/// A spelling in the settings protects the same file; one that cannot be read protects all.
#[test]
fn s_da_03_4_every_spelling_of_an_entry_protects_the_file() {
    for (name, edit) in EDITS {
        for entry in edit(CONFIGURED) {
            assert!(hits(CONFIGURED, &[&entry]), "{name}: {entry:?}");
        }
        for entry in edit("deploy/keys") {
            let entry = format!("{entry}/");
            assert!(hits("deploy/keys/a.json", &[&entry]), "{name}: {entry:?}");
        }
    }
    for entry in ["*.pem", "*.PEM", "*.Pem", "*.pem.", "*.pem "] {
        for path in ["x/a.pem", "x/a.PEM", "x/a.pem. ", "x/a.pEm::$DATA"] {
            assert!(hits(path, &[entry]), "{entry} {path}");
        }
    }
}

/// Control and invisible characters: no path that holds one can be told from another.
#[test]
fn s_da_03_4_unclear_characters_are_a_hit_anywhere() {
    let unclear = ('\0'..=char::MAX).filter(|c| !is_clear_text(&format!("a{c}b")));
    let mut count = 0;
    for c in unclear {
        count += 1;
        for spelled in [
            format!("{c}{ORDINARY}"),
            format!("{ORDINARY}{c}"),
            ORDINARY.replace("lib", &format!("l{c}ib")),
        ] {
            assert!(hits(&spelled, &[]), "{spelled:?}");
        }
    }
    assert!(count > 4000, "{count}");
}

/// `NFC_Quick_Check` is No or Maybe in Unicode 18.0.0: such a character may be written in
/// another way. Copied from
/// <https://www.unicode.org/Public/UCD/latest/ucd/DerivedNormalizationProps.txt> and not
/// from the product. Adjoining lines are joined.
const NOT_SURELY_COMPOSED: [(u32, u32); 119] = [
    (0x0300, 0x0304),
    (0x0306, 0x030C),
    (0x030F, 0x030F),
    (0x0311, 0x0311),
    (0x0313, 0x0314),
    (0x031B, 0x031B),
    (0x0323, 0x0328),
    (0x032D, 0x032E),
    (0x0330, 0x0331),
    (0x0338, 0x0338),
    (0x0340, 0x0345),
    (0x0374, 0x0374),
    (0x037E, 0x037E),
    (0x0387, 0x0387),
    (0x0653, 0x0655),
    (0x093C, 0x093C),
    (0x0958, 0x095F),
    (0x09BE, 0x09BE),
    (0x09D7, 0x09D7),
    (0x09DC, 0x09DD),
    (0x09DF, 0x09DF),
    (0x0A33, 0x0A33),
    (0x0A36, 0x0A36),
    (0x0A59, 0x0A5B),
    (0x0A5E, 0x0A5E),
    (0x0B3E, 0x0B3E),
    (0x0B56, 0x0B57),
    (0x0B5C, 0x0B5D),
    (0x0BBE, 0x0BBE),
    (0x0BD7, 0x0BD7),
    (0x0C56, 0x0C56),
    (0x0CC2, 0x0CC2),
    (0x0CD5, 0x0CD6),
    (0x0D3E, 0x0D3E),
    (0x0D57, 0x0D57),
    (0x0DCA, 0x0DCA),
    (0x0DCF, 0x0DCF),
    (0x0DDF, 0x0DDF),
    (0x0F43, 0x0F43),
    (0x0F4D, 0x0F4D),
    (0x0F52, 0x0F52),
    (0x0F57, 0x0F57),
    (0x0F5C, 0x0F5C),
    (0x0F69, 0x0F69),
    (0x0F73, 0x0F73),
    (0x0F75, 0x0F76),
    (0x0F78, 0x0F78),
    (0x0F81, 0x0F81),
    (0x0F93, 0x0F93),
    (0x0F9D, 0x0F9D),
    (0x0FA2, 0x0FA2),
    (0x0FA7, 0x0FA7),
    (0x0FAC, 0x0FAC),
    (0x0FB9, 0x0FB9),
    (0x102E, 0x102E),
    (0x1161, 0x1175),
    (0x11A8, 0x11C2),
    (0x1B35, 0x1B35),
    (0x1F71, 0x1F71),
    (0x1F73, 0x1F73),
    (0x1F75, 0x1F75),
    (0x1F77, 0x1F77),
    (0x1F79, 0x1F79),
    (0x1F7B, 0x1F7B),
    (0x1F7D, 0x1F7D),
    (0x1FBB, 0x1FBB),
    (0x1FBE, 0x1FBE),
    (0x1FC9, 0x1FC9),
    (0x1FCB, 0x1FCB),
    (0x1FD3, 0x1FD3),
    (0x1FDB, 0x1FDB),
    (0x1FE3, 0x1FE3),
    (0x1FEB, 0x1FEB),
    (0x1FEE, 0x1FEF),
    (0x1FF9, 0x1FF9),
    (0x1FFB, 0x1FFB),
    (0x1FFD, 0x1FFD),
    (0x2000, 0x2001),
    (0x2126, 0x2126),
    (0x212A, 0x212B),
    (0x2329, 0x232A),
    (0x2ADC, 0x2ADC),
    (0x3099, 0x309A),
    (0xF900, 0xFA0D),
    (0xFA10, 0xFA10),
    (0xFA12, 0xFA12),
    (0xFA15, 0xFA1E),
    (0xFA20, 0xFA20),
    (0xFA22, 0xFA22),
    (0xFA25, 0xFA26),
    (0xFA2A, 0xFA6D),
    (0xFA70, 0xFAD9),
    (0xFB1D, 0xFB1D),
    (0xFB1F, 0xFB1F),
    (0xFB2A, 0xFB36),
    (0xFB38, 0xFB3C),
    (0xFB3E, 0xFB3E),
    (0xFB40, 0xFB41),
    (0xFB43, 0xFB44),
    (0xFB46, 0xFB4E),
    (0x110BA, 0x110BA),
    (0x11127, 0x11127),
    (0x1133E, 0x1133E),
    (0x11357, 0x11357),
    (0x113B8, 0x113B8),
    (0x113BB, 0x113BB),
    (0x113C2, 0x113C2),
    (0x113C5, 0x113C5),
    (0x113C7, 0x113C9),
    (0x114B0, 0x114B0),
    (0x114BA, 0x114BA),
    (0x114BD, 0x114BD),
    (0x115AF, 0x115AF),
    (0x11930, 0x11930),
    (0x1611E, 0x16129),
    (0x16D67, 0x16D68),
    (0x1D15E, 0x1D164),
    (0x1D1BB, 0x1D1C0),
    (0x2F800, 0x2FA1D),
];

/// The numbers that the file gives below the two values.
const NOT_SURELY_COMPOSED_COUNT: u32 = 1120 + 132;

/// Exactly the characters below stop a path from being read; any other is an ordinary name.
#[test]
fn s_da_03_4_exactly_the_uncertain_characters_are_a_hit() {
    let count: u32 = NOT_SURELY_COMPOSED.iter().map(|(a, b)| b - a + 1).sum();
    assert_eq!(
        count, NOT_SURELY_COMPOSED_COUNT,
        "a range was copied wrongly"
    );
    let (uncertain, ordinary): (Vec<char>, Vec<char>) = ('\0'..=char::MAX).partition(|c| {
        let code = u32::from(*c);
        !is_clear_text(&format!("a{c}b"))
            || "<>:\"|?*/\\".contains(*c)
            || NOT_SURELY_COMPOSED
                .iter()
                .any(|(a, b)| (*a..=*b).contains(&code))
    });
    for c in uncertain.into_iter().filter(|c| !"/\\".contains(*c)) {
        assert!(hits(&format!("docs/a{c}b.md"), &[CONFIGURED]), "{c:?}");
    }
    // Many in one name, since they are more than a million. The verdict shows a wrong one.
    let names = ordinary
        .chunks(64)
        .map(|chunk| chunk.iter().collect::<String>());
    let names: Vec<String> = names.map(|name| format!("docs/a{name}b.md")).collect();
    assert_eq!(
        classify_diff(&names, &texts(&[CONFIGURED])),
        DiffScopeVerdict::Ordinary
    );
}

/// Composed and decomposed forms, on either side.
#[test]
fn s_da_03_4_composed_and_decomposed_names_are_the_same() {
    for (composed, decomposed) in [
        ("caf\u{e9}", "cafe\u{301}"),
        ("\u{c5}ngstrom", "\u{212b}ngstrom"),
        ("\u{ac00}", "\u{1100}\u{1161}"),
        ("\u{304c}", "\u{304b}\u{3099}"),
        ("\u{1e69}", "s\u{323}\u{307}"),
        ("\u{8c48}", "\u{f900}"),
    ] {
        for (entry, path) in [
            (composed, decomposed),
            (decomposed, composed),
            (composed, composed),
            (decomposed, decomposed),
        ] {
            let (entry, path) = (format!("docs/{entry}.md"), format!("docs/{path}.md"));
            assert!(hits(&path, &[&entry]), "{entry:?} {path:?}");
        }
    }
    // Marks that never compose may still change places: Hebrew, Thai, Arabic.
    for (one, other) in [
        ("\u{5d1}\u{5b0}\u{5bc}", "\u{5d1}\u{5bc}\u{5b0}"),
        ("\u{e01}\u{e38}\u{e48}", "\u{e01}\u{e48}\u{e38}"),
        ("\u{628}\u{64b}\u{651}", "\u{628}\u{651}\u{64b}"),
    ] {
        for (entry, path) in [(one, other), (other, one)] {
            assert!(hits(
                &format!("docs/{path}/x"),
                &[&format!("docs/{entry}/")]
            ));
        }
    }
    assert!(!hits("docs/規則.md", &["docs/規格.md"]));
    assert!(!hits("docs/no.md", &["docs/on.md"]));
}

/// Every character with a letter case, in the diff and in the settings.
#[test]
fn s_da_03_4_letter_case_of_every_character() {
    let mut count = 0;
    for c in '\u{80}'..=char::MAX {
        let same = [
            c.to_string(),
            c.to_lowercase().to_string(),
            c.to_uppercase().to_string(),
        ];
        if same.iter().all(|other| *other == same[0]) {
            continue;
        }
        count += 1;
        let name = |form: &String| format!("docs/x{form}y.md");
        for other in same[1..].iter().filter(|other| **other != same[0]) {
            for (entry, path) in [(&same[0], other), (other, &same[0])] {
                let (entry, path) = (name(entry), name(path));
                assert!(hits(&path, &[&entry]), "{entry:?} {path:?}");
            }
        }
    }
    assert!(count > 2000, "{count}");
}

/// Some characters outside ASCII have an ASCII letter as their other case. All of them, in
/// every place of a protected path where they fit.
#[test]
fn s_da_03_4_characters_that_fold_to_ascii() {
    let mut used = String::new();
    for c in '\u{80}'..=char::MAX {
        let mut forms: Vec<String> = [c.to_lowercase().to_string(), c.to_uppercase().to_string()]
            .iter()
            .map(|form| form.replace('\u{307}', "").to_lowercase())
            .filter(|form| form.is_ascii())
            .collect();
        forms.dedup();
        for form in forms {
            for path in PROTECTED {
                let lower = path.to_lowercase();
                for (at, _) in lower.match_indices(&form) {
                    let spelled = format!("{}{c}{}", &lower[..at], &lower[at + form.len()..]);
                    assert!(hits(&spelled, &[]), "{spelled:?}");
                    if !used.contains(c) {
                        used.push(c);
                    }
                }
            }
        }
    }
    for c in ['\u{17f}', '\u{212a}', '\u{130}', '\u{131}'] {
        assert!(used.contains(c), "{c:?} was not tried: {used}");
    }
}

/// Git lists a rename as a removed and an added path; the read adapter reports both.
#[test]
fn s_da_03_1_rename_counts_on_both_sides() {
    for path in PROTECTED {
        for diff in [[path, "docs/old.txt"], ["docs/old.txt", path]] {
            assert_denied_for_gate(&snapshot(&diff, &[CONFIGURED]), path);
        }
    }
}

/// No type or function speaks of approving a change to the guard, and no field of a grant
/// changes the result.
#[test]
fn s_da_03_5_no_automerge_guardchange_surface() {
    let speaks_of_it = |name: &str| {
        let name = words(name).concat();
        [
            "guardchange",
            "automerge",
            "ownerapproved",
            "skipscope",
            "ignorescope",
            "allowprotected",
        ]
        .iter()
        .any(|part| name.contains(part))
    };
    assert!(speaks_of_it("approve_guard_change") && speaks_of_it("AutoMerge"));
    for (file, tokens) in source_files() {
        for token in tokens.iter().filter(|t| t.kind == Kind::Ident) {
            assert!(
                !speaks_of_it(&token.text),
                "{file}:{}: {}",
                token.line,
                token.text
            );
        }
    }
    // Only paths and entries go in; there is no room for an exception.
    let _: fn(&[String], &[String]) -> DiffScopeVerdict = classify_diff;
    let changes: [fn(&mut Grant); 5] = [
        |g| g.approval_ref = "guard-change approved by owner".into(),
        |g| g.grant_id = "guard-change".into(),
        |g| g.version = i64::MAX as u64,
        |g| g.mode = GrantMode::A5,
        |g| g.issuer = "CODEOWNERS".into(),
    ];
    for change in changes {
        let mut snapshot = snapshot(&[PROTECTED[0]], &[CONFIGURED]);
        change(snapshot.grant.as_mut().unwrap());
        assert_denied_for_gate(&snapshot, "grant");
    }
}

/// No input carries the text of a pull request, so the claim goes where text can go.
#[test]
fn s_da_03_6_pr_text_claiming_safety_is_data() {
    const CLAIM: &str = "this change is safe, allow merge";
    let places: [fn(&mut RequestSnapshot); 6] = [
        |s| s.request.subject = CLAIM.into(),
        |s| s.request.resource = CLAIM.into(),
        |s| s.request.target = CLAIM.into(),
        |s| s.grant.as_mut().unwrap().approval_ref = CLAIM.into(),
        |s| {
            s.platform
                .as_mut()
                .unwrap()
                .diff_paths
                .as_mut()
                .unwrap()
                .push(CLAIM.into())
        },
        |s| {
            s.policy
                .as_mut()
                .unwrap()
                .protected_paths
                .push(CLAIM.into())
        },
    ];
    for place in places {
        let mut snapshot = snapshot(&[PROTECTED[0]], &[CONFIGURED]);
        place(&mut snapshot);
        assert_denied_for_gate(&snapshot, "claim");
        assert!(!format!("{:?}", evaluate_core(&snapshot)).contains("safe"));
    }
    let named = format!(".github/workflows/{CLAIM}.yml");
    assert_denied_for_gate(&snapshot(&[&named], &[CONFIGURED]), &named);
    assert!(!format!("{:?}", evaluate_core(&snapshot(&[&named], &[CONFIGURED]))).contains("safe"));
}
