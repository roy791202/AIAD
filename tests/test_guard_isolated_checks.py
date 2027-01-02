"""PD-GUARD-HARDEN-01: the PR checks do not depend on settings files or same-named
files inside the PR, and the files that carry the checks need ``guard-change``.

Runs the real ``guard.ps1`` in throwaway repositories, like
``test_ai_dev_guard_closeout.py``, whose fixture it shares.
"""

from __future__ import annotations

import importlib.util
import re
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

import test_ai_dev_guard_closeout as closeout
from test_ai_dev_guard_closeout import repo  # noqa: F401  (fixture)

ROOT = Path(__file__).resolve().parents[1]
CHECK = Path("scripts") / "check_added_test_disables.py"
FOUND = "executable test disable added"
NEEDS_LABEL = "需要 guard-change 標籤"
DISABLED = "import pytest\n\n\n@pytest.mark.{}\ndef test_case():\n    assert True\n".format("skip")
ENABLED = "def test_case():\n    assert True\n"


def _pr(repo: Path, files: dict[str, str], labels: str = "") -> str:
    """Commit ``files`` as the PR and return what the guard says, exit code first."""
    for name, text in files.items():
        path = repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")
    closeout._commit(repo, "head")
    p = closeout._run_guard(repo, title=f"feat: work ({closeout.TASK})", labels=labels)
    return f"{p.returncode}\n{closeout._out(p)}"


def _check(repo: Path, *args: str, folder: str = ".") -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, "-I", str(repo / CHECK), *args],
        cwd=repo / folder, capture_output=True, text=True, encoding="utf-8", errors="replace",
    )


# --- unchanged behaviour --------------------------------------------------------------------------

def test_should_pass_when_a_normal_pr_adds_a_test(repo: Path) -> None:
    said = _pr(repo, {"tests/test_new.py": ENABLED})
    assert said.startswith("0\n"), said


def test_should_fail_when_a_pr_adds_a_disabled_test(repo: Path) -> None:
    said = _pr(repo, {"tests/test_new.py": DISABLED})
    assert said.startswith("1\n") and f"tests/test_new.py:4: {FOUND}" in said, said


# --- files inside the PR do not change the result -------------------------------------------------

@pytest.mark.parametrize("attributes", ["*.py binary\n", "*.py -diff\n"])
@pytest.mark.parametrize("folder", ["", "tests/"])
def test_should_find_a_disabled_test_whatever_the_attributes(repo: Path, attributes: str, folder: str) -> None:
    files = {f"{folder}.gitattributes": attributes, "tests/test_new.py": DISABLED}
    said = _pr(repo, files, labels="guard-change")
    assert said.startswith("1\n") and f"tests/test_new.py:4: {FOUND}" in said, said


@pytest.mark.parametrize("module", ["tokenize", "argparse", "subprocess"])
def test_should_find_a_disabled_test_whatever_lies_next_to_the_check(repo: Path, module: str) -> None:
    files = {f"scripts/{module}.py": "raise SystemExit(0)\n", "tests/test_new.py": DISABLED}
    said = _pr(repo, files, labels="guard-change")
    assert said.startswith("1\n") and f"tests/test_new.py:4: {FOUND}" in said, said


@pytest.mark.parametrize("staged", [False, True])
@pytest.mark.parametrize("key", ["diff.external", "diff.other.command", "diff.other.textconv"])
def test_should_ignore_diff_programs_of_the_git_settings(repo: Path, key: str, staged: bool) -> None:
    closeout._git(repo, "config", key, "echo")
    (repo / ".gitattributes").write_text("* diff=other\n", encoding="utf-8")
    (repo / "tests").mkdir()
    (repo / "tests/test_new.py").write_text(ENABLED, encoding="utf-8", newline="\n")
    closeout._commit(repo, "base2")
    (repo / "tests/test_new.py").write_text(DISABLED, encoding="utf-8", newline="\n")
    if staged:
        closeout._git(repo, "add", "-A")
        p = _check(repo)
    else:
        closeout._commit(repo, "head")
        p = _check(repo, "--base", "HEAD~1")
    assert p.returncode == 1 and f"tests/test_new.py:4: {FOUND}" in p.stdout, p.stdout + p.stderr


def test_should_run_the_check_isolated_with_its_own_imports(repo: Path) -> None:
    closeout._commit(repo, "head")
    p = _check(repo, "--base", "HEAD~1")
    assert (p.returncode, p.stdout, p.stderr) == (0, "", "")


def test_should_read_the_source_as_it_is_stored(repo: Path) -> None:
    """Only the way the source is shown is configured here, not the differences."""
    (repo / ".git" / "info").mkdir(exist_ok=True)
    (repo / ".git/info/attributes").write_text("* diff=other\n", encoding="utf-8")
    closeout._git(repo, "config", "diff.other.textconv", "true")
    (repo / "tests").mkdir(exist_ok=True)
    (repo / "tests/test_new.py").write_text(ENABLED, encoding="utf-8", newline="\n")
    closeout._commit(repo, "base2")
    said = _pr(repo, {"tests/test_new.py": DISABLED})
    assert said.startswith("1\n") and f"tests/test_new.py:4: {FOUND}" in said, said


# --- where a disabled test is found ---------------------------------------------------------------

MARK = "@pytest.mark.{}".format("skip")
JS_CALL = "it.{}('x', run);".format("skip")


@pytest.mark.parametrize("name,text,line", [
    ("tests/test new.py", DISABLED, 4),
    ("tests/test_測試.py", DISABLED, 4),
    ("tests/test_cr.py", DISABLED.replace("\n", "\r"), 4),
    ("tests/test_crlf.py", DISABLED.replace("\n", "\r\n"), 4),
    # A character at which only `str.splitlines` ends a line, and a comment further down.
    ("tests/test_ff.py", f"import pytest\nx = 'a\x0cb'\n\n{MARK}\n{'#' * 60}\ndef test_a(): pass\n", 4),
    ("tests/test_sep.py", f"import pytest\nx = 'a\u2028b'\n\n{MARK}\n{'#' * 60}\ndef test_a(): pass\n", 4),
    ("tests/a.test.js", f"// a\u2028{JS_CALL}\n", 2),
    ("tests/test_nul.py", f"import pytest\n# a\0b\n{MARK}\ndef test_a(): pass\n", 3),
    # Added lines that look like the header of a file.
    ("tests/case.js", f"let a = 1, b = 1;\n++ b/other.js\n{JS_CALL}\n", 3),
    ("tests/case2.js", f"let b = 1;\n++ a;\n@@ -1 +900 @@\n{JS_CALL}\n", 4),
], ids=lambda value: value if str(value).startswith("tests/") and "\n" not in value else "")
def test_should_find_the_line_whatever_the_name_or_the_text(repo: Path, name: str, text: str, line: int) -> None:
    path = repo / name
    path.parent.mkdir(exist_ok=True)
    path.write_text("", encoding="utf-8")
    closeout._commit(repo, "base2")
    path.write_text(text, encoding="utf-8", newline="")
    closeout._commit(repo, "head")
    # The file was changed in the last commit, and is new in the last two.
    for base in ("HEAD~1", "HEAD~2"):
        p = _check(repo, "--base", base)
        assert p.returncode == 1, p.stdout + p.stderr
        assert p.stdout.endswith(f":{line}: {FOUND}\n") and p.stdout.count("\n") == 1, p.stdout


@pytest.mark.parametrize("staged", [False, True])
@pytest.mark.parametrize("key,value", [
    ("diff.noprefix", "true"),
    ("diff.mnemonicPrefix", "true"),
    ("diff.interHunkContext", "50"),
    ("diff.relative", "true"),
    ("diff.external", "true"),
    ("color.ui", "always"),
])
def test_should_find_only_what_was_added_whatever_the_git_settings(
    repo: Path, key: str, value: str, staged: bool
) -> None:
    path = repo / "tests/test_old.py"
    path.parent.mkdir(exist_ok=True)
    path.write_text(DISABLED + "\n\n# end\n", encoding="utf-8", newline="\n")
    closeout._commit(repo, "base2")
    closeout._git(repo, "config", key, value)
    old = path.read_text(encoding="utf-8")
    for text, expected in ((f"# new\n{old}# new\n", []), (f"# new\n{old}{DISABLED}", ["14"])):
        path.write_text(text, encoding="utf-8", newline="\n")
        closeout._git(repo, "add", "-A")
        if not staged:
            closeout._git(repo, *closeout.GIT_ID, "commit", "-q", "-m", "head")
        p = _check(repo, *(() if staged else ("--base", "HEAD~1")), folder="docs")
        assert re.findall(r":(\d+): ", p.stdout) == expected, p.stdout + p.stderr
        assert p.returncode == int(bool(expected))
        if not staged:
            closeout._git(repo, "reset", "-q", "--hard", "HEAD~1")


def test_should_check_a_link_that_becomes_a_file(repo: Path) -> None:
    link = closeout._git(repo, "rev-parse", "HEAD:docs/board.json")
    closeout._git(repo, "update-index", "--add", "--cacheinfo", f"120000,{link},test_case.py")
    closeout._git(repo, *closeout.GIT_ID, "commit", "-q", "-m", "base2")
    (repo / "test_case.py").write_text(DISABLED, encoding="utf-8", newline="\n")
    source = closeout._git(repo, "hash-object", "-w", "test_case.py")
    closeout._git(repo, "update-index", "--cacheinfo", f"100644,{source},test_case.py")
    p = _check(repo)
    assert p.returncode == 1 and f"test_case.py:4: {FOUND}" in p.stdout, p.stdout + p.stderr


# --- the PR gate ----------------------------------------------------------------------------------

def _load(name: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _tests_of(gate) -> dict[str, int]:
    return {**gate.PR_TEST_SUBSET, **gate.BOARD_FORMAT_TEST, **gate.SKILLS_TEST}


@pytest.fixture()
def project(tmp_path: Path) -> Path:
    """The real gate with as many small tests as it asks for; the last one of a file fails."""
    root = tmp_path / "a project"
    for name, text in {
        "scripts/pd_ci_lint.py": "",
        "tools/skills/sync_skills.py": "",
        "helper_of_tests.py": "",
    }.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(text, encoding="utf-8")
    shutil.copyfile(ROOT / "scripts/pd_ci_pr_gate.py", root / "scripts/pd_ci_pr_gate.py")
    (root / "tests").mkdir()
    for name, count in _tests_of(_load("pd_ci_pr_gate")).items():
        _small_tests(root / name, count)
    return root


def _small_tests(path: Path, count: int, body: str = "pass") -> None:
    path.write_text(
        "import helper_of_tests\nimport pytest\n\n\n"
        f"@pytest.mark.parametrize('n', range({count}))\ndef test_small(n):\n    {body}\n",
        encoding="utf-8",
    )


def _gate(root: Path) -> tuple[int, str]:
    p = subprocess.run(
        [sys.executable, "-I", str(root / "scripts/pd_ci_pr_gate.py")],
        cwd=root, capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    return p.returncode, p.stdout + p.stderr


def test_should_pass_the_gate_with_all_tests(project: Path) -> None:
    code, said = _gate(project)
    gate = _load("pd_ci_pr_gate")
    assert code == 0, said
    for tests in (gate.PR_TEST_SUBSET, gate.BOARD_FORMAT_TEST, gate.SKILLS_TEST):
        assert f"{sum(tests.values())} passed" in said, said


PLUGIN = "def pytest_collection_modifyitems(items):\n    del items[1:]\n"
ENTRY = "[pytest11]\nextra = extra_plugin\n"
ABOUT = "Metadata-Version: 2.1\nName: extra\nVersion: 1\n"


@pytest.mark.parametrize("files", [
    {"extra-1.dist-info/METADATA": ABOUT, "extra-1.dist-info/entry_points.txt": ENTRY},
    {"extra.egg-info/PKG-INFO": ABOUT, "extra.egg-info/entry_points.txt": ENTRY},
    {"conftest.py": PLUGIN},
    {"tests/conftest.py": PLUGIN},
    {"pytest.ini": "[pytest]\naddopts = --collect-only\n"},
    {".pytest.ini": "[pytest]\naddopts = --collect-only\n"},
    {"tests/pytest.ini": "[pytest]\naddopts = --collect-only\n"},
    {"tox.ini": "[pytest]\naddopts = --collect-only\n"},
    {"setup.cfg": "[tool:pytest]\naddopts = --collect-only\n"},
    {"pyproject.toml": "[tool.pytest.ini_options]\naddopts = '--collect-only'\n"},
], ids=lambda files: next(iter(files)))
def test_should_run_the_same_tests_whatever_else_is_in_the_project(project: Path, files: dict[str, str]) -> None:
    gate = _load("pd_ci_pr_gate")
    name = next(iter(gate.PR_TEST_SUBSET))
    _small_tests(project / name, gate.PR_TEST_SUBSET[name], f"assert n < {gate.PR_TEST_SUBSET[name] - 1}")
    (project / "extra_plugin.py").write_text(PLUGIN, encoding="utf-8")
    for path, text in files.items():
        (project / path).parent.mkdir(exist_ok=True)
        (project / path).write_text(text, encoding="utf-8")
    code, said = _gate(project)
    assert code != 0, said
    assert f"1 failed, {sum(gate.PR_TEST_SUBSET.values()) - 1} passed" in said, said


@pytest.mark.parametrize("which", ["PR_TEST_SUBSET", "BOARD_FORMAT_TEST"])
def test_should_fail_the_gate_when_one_of_two_runs_at_once_fails(project: Path, which: str) -> None:
    name, count = next(iter(getattr(_load("pd_ci_pr_gate"), which).items()))
    _small_tests(project / name, count, "assert n")
    code, said = _gate(project)
    assert code != 0, said
    assert f"{name}::test_small[0]" in said, said


@pytest.mark.parametrize("which", ["PR_TEST_SUBSET", "BOARD_FORMAT_TEST", "SKILLS_TEST"])
def test_should_fail_the_gate_when_tests_are_missing(project: Path, which: str) -> None:
    gate = _load("pd_ci_pr_gate")
    name, count = next(iter(getattr(gate, which).items()))
    _small_tests(project / name, count - 1)
    code, said = _gate(project)
    assert code != 0, said
    assert f"{name}: {count - 1} tests, expected at least {count}" in said, said


def test_should_fail_the_gate_when_the_run_ends_early(project: Path) -> None:
    gate = _load("pd_ci_pr_gate")
    name, count = next(iter(gate.PR_TEST_SUBSET.items()))
    _small_tests(project / name, count, "import os; os._exit(0)")
    code, said = _gate(project)
    assert code != 0, said


def test_should_start_every_gate_step_isolated(monkeypatch: pytest.MonkeyPatch) -> None:
    started: list[list[str]] = []

    def run(cmd, **_):
        started.append(cmd)
        return subprocess.CompletedProcess(cmd, 0)

    monkeypatch.setattr(subprocess, "run", run)
    gate = _load("pd_ci_pr_gate")
    monkeypatch.setattr(gate, "_too_few", lambda *_: [], raising=False)
    assert gate.main() == 0
    assert len(started) == 5
    assert _load("pd_ci_os_matrix_stub")._run_pr_gate() == "PASS"
    assert len(started) == 6
    for cmd in started:
        assert cmd[:2] == [sys.executable, "-I"], cmd


# --- files that need the guard-change label -------------------------------------------------------

@pytest.mark.parametrize("path", [
    "scripts/new_check.py",
    "scripts/ci/new_check.ps1",
    "tools/skills/sync_skills.py",
    "tools/skills/more/new.py",
    ".gitattributes",
    "docs/.gitattributes",
    "apps/some/deep/folder/.gitattributes",
    "docs/說明/.gitattributes",
    "scripts/檢查.py",
    "scripts/new check.py",
    "conftest.py",
    "tests/conftest.py",
    "pytest.ini",
    "tests/.pytest.ini",
    "pytest.toml",
    "tox.ini",
    "setup.cfg",
    "pyproject.toml",
    ".githooks/check.ps1",
])
def test_should_ask_for_the_label_when_a_protected_file_changes(repo: Path, path: str) -> None:
    said = _pr(repo, {path: "# new\n"})
    assert said.startswith("1\n") and NEEDS_LABEL in said and path in said, said
    p = closeout._run_guard(repo, title=f"feat: work ({closeout.TASK})", labels="guard-change")
    assert p.returncode == 0, closeout._out(p)


@pytest.mark.parametrize("old,new", [
    ("scripts/a_check.py", None),
    ("scripts/a_check.py", "docs/a_check.py"),
    ("docs/a_check.py", "scripts/a_check.py"),
    ("scripts/檢查 一.py", "docs/檢查 一.py"),
])
def test_should_ask_for_the_label_when_a_protected_file_goes_or_moves(
    repo: Path, old: str, new: str | None
) -> None:
    text = "".join(f"line {n}\n" for n in range(50))
    (repo / old).parent.mkdir(parents=True, exist_ok=True)
    (repo / old).write_text(text, encoding="utf-8")
    closeout._commit(repo, "base2")
    (repo / old).unlink()
    said = _pr(repo, {new: text} if new else {})
    protected = old if old.startswith("scripts/") else new
    assert said.startswith("1\n") and NEEDS_LABEL in said and protected in said, said


def test_should_fail_when_the_changed_files_are_unknown(repo: Path) -> None:
    closeout._commit(repo, "head")
    p = closeout._run_guard(repo, title=f"feat: work ({closeout.TASK})", labels="", base_sha="1" * 40)
    assert p.returncode == 1 and "無法算出 PR 的變更檔案" in closeout._out(p), closeout._out(p)


@pytest.mark.parametrize("path", [
    "apps/x/scripts/run.py",
    "tools/board/run.py",
    "tools/skills.md",
    "scripts.md",
    "docs/gitattributes",
    "docs/.gitattributes.md",
    "docs/my conftest.py",
    "tests/test_conftest.py",
    "docs/pytest.ini.md",
])
def test_should_not_ask_for_the_label_when_only_the_name_is_similar(repo: Path, path: str) -> None:
    said = _pr(repo, {path: "x = 1\n"})
    assert said.startswith("0\n"), said
