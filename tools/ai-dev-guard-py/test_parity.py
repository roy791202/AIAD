"""Differential-parity gate: the Python port vs the repo's AUTHORITATIVE PowerShell.

Runs parity.py (validate_board vs validate-board.ps1) and parity_guard.py
(guard_core/guard_cli vs guard.ps1), both pointed at the committed
.github/ai-dev-guard/*.ps1. Each must exit 0.

Needs pwsh (PowerShell 7). When pwsh is absent (e.g. a Linux CI runner without
it) the whole module is skipped rather than failing — same gating the repo's
tests/test_ai_dev_guard_closeout.py uses. GitHub's ubuntu-latest ships pwsh.
"""
from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

import pytest

HERE = Path(__file__).resolve().parent

PWSH = shutil.which("pwsh")
if PWSH is None:
    pytest.skip("pwsh (PowerShell 7) not installed: parity tests NOT RUN",  # ci:allow-test-disable: pwsh presence guard (CI ubuntu has pwsh)
                allow_module_level=True)


def _run(script: str) -> None:
    proc = subprocess.run([sys.executable, str(HERE / script)], cwd=str(HERE),
                          capture_output=True, text=True, encoding="utf-8", errors="replace")
    report = proc.stdout + proc.stderr
    assert proc.returncode == 0, f"{script} parity failed:\n{report}"


def test_validate_board_parity_vs_authoritative_ps1() -> None:
    _run("parity.py")


def test_guard_core_parity_vs_authoritative_ps1() -> None:
    _run("parity_guard.py")
