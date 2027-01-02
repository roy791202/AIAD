#!/usr/bin/env python3
"""PD-CI-01 — PR gate entry (lint + fixed unit/smoke-adjacent pytest subset + AI-dev skills checks).

Local equivalent of ``.github/workflows/pr-gate.yml``.
Any step failure → exit 1 (never treat as green).

Usage (from repo root)::

    python scripts/pd_ci_pr_gate.py
"""

from __future__ import annotations

import os
import shlex
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ElementTree
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LINT = ROOT / "scripts" / "pd_ci_lint.py"
SKILLS_SYNC = ROOT / "tools" / "skills" / "sync_skills.py"

# Fixed PR test subset (unit; no cargo / no elevated MSI).
# Keep in sync with docs/CI-PR-GATE.md and .github/workflows/pr-gate.yml.
# The number is how many tests the file has at least; with fewer the gate fails. New
# tests need no change here; raise the number now and then. Lower it only with a reason.
PR_TEST_SUBSET = {
    "tests/test_board_rules.py": 12,
    "tests/test_board_files.py": 20,
    "tests/test_stats.py": 3,
    "tests/test_schedule.py": 11,
    "tests/test_dispatcher.py": 34,
    # PD-CI-GUARD-CLOSEOUT-01: AI Dev Guard behaviour (needs pwsh; built into ubuntu-latest).
    "tests/test_ai_dev_guard_closeout.py": 93,
    # PD-CI-GUARD-HARDEN-01: the three validate-board.ps1 copies stay byte-identical.
    "tests/test_validate_board_copies.py": 2,
    # PD-GUARD-HARDEN-01: the checks do not depend on settings or same-named files in the PR.
    "tests/test_guard_isolated_checks.py": 88,
    # PD-GUARD-BOARD-SCOPE-01: a Task PR changes only the board cards that belong to it.
    "tests/test_ai_dev_guard_board_scope.py": 300,
}
# The same card; runs beside the subset because both take minutes.
BOARD_FORMAT_TEST = {"tests/test_ai_dev_guard_board_format.py": 79}
SKILLS_TEST = {"tests/test_skills_sync.py": 26}

# Isolated: Python and pytest are loaded without looking into the repository.
PYTHON = (sys.executable, "-I")


def _environment() -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PYTEST_")}
    env.setdefault("PYTHONUNBUFFERED", "1")
    # No plugin is needed; one that is has to be named with -p in _run_tests.
    env["PYTEST_DISABLE_PLUGIN_AUTOLOAD"] = "1"
    return env


def _run(cmd: list[str], label: str, *, output: Path | None = None) -> int:
    """Run ``cmd``. With ``output`` what it says goes there first and is printed when it has ended."""
    print(f"PD-CI-01 {label}:", " ".join(cmd), flush=True)
    if output is None:
        proc = subprocess.run(cmd, cwd=str(ROOT), env=_environment(), check=False)
    else:
        with output.open("wb") as said:
            proc = subprocess.run(cmd, cwd=str(ROOT), env=_environment(), check=False, stdout=said, stderr=subprocess.STDOUT)
        sys.stdout.flush()
        sys.stdout.buffer.write(output.read_bytes())
        sys.stdout.flush()
    if proc.returncode != 0:
        print(f"PD-CI-01 {label} FAIL (exit {proc.returncode})", file=sys.stderr, flush=True)
        return 1
    print(f"PD-CI-01 {label} PASS", flush=True)
    return 0


def _too_few(tests: dict[str, int], report: Path) -> list[str]:
    """What is missing in the report of a run that says it passed."""
    try:
        cases = list(ElementTree.parse(report).iter("testcase"))
    except (OSError, ElementTree.ParseError):
        return ["the run left no complete report"]
    # `tests.test_x` or `tests.test_x.TestClass`
    counts = Counter(".".join(case.get("classname", "").split(".")[:2]) for case in cases)
    found = {name: counts[name.removesuffix(".py").replace("/", ".")] for name in tests}
    return [
        f"{name}: {found[name]} tests, expected at least {least}"
        for name, least in tests.items()
        if found[name] < least
    ]


def _run_tests(tests: dict[str, int], label: str, *python_options: str, beside: bool = False) -> int:
    """Run ``tests`` with the settings given here and no others. ``beside``: while another run prints."""
    with tempfile.TemporaryDirectory() as folder:
        settings, report = Path(folder) / "pytest.ini", Path(folder) / "report.xml"
        settings.write_text("[pytest]\n", encoding="utf-8")
        cmd = [
            *PYTHON, *python_options, "-m", "pytest",
            "-c", str(settings), "--rootdir", str(ROOT), "--noconftest",
            # Only now is the repository added, for what the tests import.
            "-o", f"pythonpath={shlex.quote(ROOT.as_posix())}",
            f"--junitxml={report}", *tests, "-q", "--tb=short",
        ]
        if _run(cmd, label, output=Path(folder) / "output.txt" if beside else None) != 0:
            return 1
        missing = _too_few(tests, report)
    for line in missing:
        print(f"PD-CI-01 {label} FAIL: {line}", file=sys.stderr, flush=True)
    return int(bool(missing))


def main() -> int:
    if not LINT.is_file():
        print(f"FAIL: missing {LINT}", file=sys.stderr)
        return 1

    if _run([*PYTHON, str(LINT)], "lint") != 0:
        print("PD-CI-01 PR gate FAIL", file=sys.stderr)
        return 1

    missing = [p for p in {**PR_TEST_SUBSET, **BOARD_FORMAT_TEST} if not (ROOT / p).is_file()]
    if missing:
        for p in missing:
            print(f"FAIL: missing test {p}", file=sys.stderr)
        print("PD-CI-01 PR gate FAIL", file=sys.stderr)
        return 1

    with ThreadPoolExecutor(1) as pool:
        board_format = pool.submit(_run_tests, BOARD_FORMAT_TEST, "board-format", beside=True)
        subset = _run_tests(PR_TEST_SUBSET, "test-subset")
    if subset != 0 or board_format.result() != 0:
        print("PD-CI-01 PR gate FAIL", file=sys.stderr)
        return 1

    # PD-CI-SKILLS-GATE-01: AI-dev skills generated copies in sync + skills tests.
    # --check covers tracked targets only (gitignored .claude/skills is skipped),
    # so CI needs no local generation step.
    if not SKILLS_SYNC.is_file() or not all((ROOT / p).is_file() for p in SKILLS_TEST):
        print(f"FAIL: missing {SKILLS_SYNC} or {', '.join(SKILLS_TEST)}", file=sys.stderr)
        print("PD-CI-01 PR gate FAIL", file=sys.stderr)
        return 1
    check = [*PYTHON, "-X", "utf8", str(SKILLS_SYNC), "--check"]
    if (
        _run(check, "skills-sync-check") != 0
        or _run_tests(SKILLS_TEST, "skills-test", "-X", "utf8") != 0
    ):
        print("PD-CI-01 PR gate FAIL", file=sys.stderr)
        return 1

    print("PD-CI-01 PR gate PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
