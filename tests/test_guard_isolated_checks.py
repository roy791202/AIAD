"""PD-GUARD-HARDEN-01: the PR checks do not depend on settings files or same-named
files inside the PR, and the files that carry the checks need ``guard-change``.

Runs the real ``guard.ps1`` in throwaway repositories, like
``test_ai_dev_guard_closeout.py``, whose fixture it shares.
"""

from __future__ import annotations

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


def _check(repo: Path, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, "-I", str(repo / CHECK), *args],
        cwd=repo, capture_output=True, text=True, encoding="utf-8", errors="replace",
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
    (repo / ".gitattributes").write_text("*.py diff=other\n", encoding="utf-8")
    (repo / "tests").mkdir()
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


def test_should_start_every_gate_step_isolated(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.syspath_prepend(str(ROOT / "scripts"))
    import pd_ci_pr_gate as gate

    started: list[list[str]] = []
    monkeypatch.setattr(gate, "_run", lambda cmd, label: started.append(cmd) or 0)
    assert gate.main() == 0
    assert len(started) == 4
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
    ".githooks/check.ps1",
])
def test_should_ask_for_the_label_when_a_protected_file_changes(repo: Path, path: str) -> None:
    said = _pr(repo, {path: "# new\n"})
    assert said.startswith("1\n") and NEEDS_LABEL in said and path in said, said
    p = closeout._run_guard(repo, title=f"feat: work ({closeout.TASK})", labels="guard-change")
    assert p.returncode == 0, closeout._out(p)


@pytest.mark.parametrize("path", [
    "apps/x/scripts/run.py",
    "tools/board/run.py",
    "tools/skills.md",
    "scripts.md",
    "docs/gitattributes",
    "docs/.gitattributes.md",
])
def test_should_not_ask_for_the_label_when_only_the_name_is_similar(repo: Path, path: str) -> None:
    said = _pr(repo, {path: "x = 1\n"})
    assert said.startswith("0\n"), said
