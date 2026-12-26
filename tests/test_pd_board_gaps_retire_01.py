"""PD-BOARD-GAPS-RETIRE-01 — retire the old HTML board (board_watch) + dispatch toolchain.

The desktop app now reads ``docs/board.json`` (decision PD-BOARD-GAPS-LIVE-DEC-01 = A),
so the retired ``PROJECT-BOARD.html`` toolchain has no reader and is removed.

AC coverage encoded here:
  * AC-C1-1 — retired files/modules are gone and the active dev/CI Python surface
    (``tools/board`` + ``tests``) holds no live ``board_watch`` / ``board_core.snapshot_safe``
    import. Historical-evidence trees (``docs/requirements-confirmation``,
    ``apps/**/review-results``) are frozen and excluded; removal-marker strings are allowed.
  * AC-C1-2 — the kept hexagonal core (json_store / domain / ports / package) still imports.

AC-C1-3 (historical scripts import), AC-C1-4 (pd_ci_pr_gate / pytest / sync_skills --check)
and AC-C1-5 (sgenaxis/core/dispatcher.py untouched) are verified by their own commands/CI.
"""
from __future__ import annotations

import importlib
import sys
from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parents[1]
BOARD_DIR = REPO / "tools" / "board"
CORE_DIR = BOARD_DIR / "board_core"

# Every retired artifact named by the card's delete list, plus test_rel_ui_smoke.py
# (handed to this card by PD-BOARD-GAPS-RELEASE-01: it proves the retired HTML #release
# view and imports the deleted snapshot_safe).
RETIRED_PATHS = [
    REPO / "docs" / "board_watch.py",
    REPO / "docs" / "start-board-watch.cmd",
    BOARD_DIR / "board.py",
    BOARD_DIR / "SNAPSHOT-SAFE.md",
    BOARD_DIR / "test_snapshot_safe.py",
    BOARD_DIR / "dispatch-agents.json",
    BOARD_DIR / "claude-dispatch-settings.json",
    BOARD_DIR / "test_rel_ui_smoke.py",
    BOARD_DIR / "report-inbox" / "README.md",
    CORE_DIR / "snapshot_safe.py",
    CORE_DIR / "dispatch.py",
    CORE_DIR / "dispatch_config.py",
    CORE_DIR / "dispatch_store.py",
    CORE_DIR / "dispatcher.py",
    CORE_DIR / "report_channels.py",
    CORE_DIR / "report_inbox.py",
    CORE_DIR / "subprocess_launcher.py",
    CORE_DIR / "usecases.py",
    CORE_DIR / "pm.py",
    REPO / "tests" / "test_board_orange.py",
    REPO / "tests" / "test_board_owner_action.py",
    REPO / "tests" / "test_board_orange_ui.py",
]

KEPT_MODULES = ["board_core", "board_core.json_store", "board_core.domain", "board_core.ports"]
RETIRED_CORE_MODULES = ["snapshot_safe", "dispatch", "dispatch_config", "dispatch_store",
                        "dispatcher", "report_channels", "report_inbox",
                        "subprocess_launcher", "usecases", "pm"]


def _ensure_board_on_path() -> None:
    if str(BOARD_DIR) not in sys.path:
        sys.path.insert(0, str(BOARD_DIR))


@pytest.mark.parametrize("path", RETIRED_PATHS, ids=lambda p: str(p.relative_to(REPO)).replace("\\", "/"))
def test_c1_1_retired_artifact_removed(path):
    assert not path.exists(), "retired artifact still present: %s" % path.relative_to(REPO)


def test_c1_2_kept_board_core_modules_import():
    _ensure_board_on_path()
    for name in KEPT_MODULES:
        sys.modules.pop(name, None)
    for name in KEPT_MODULES:
        module = importlib.import_module(name)
        assert module is not None, "kept module failed to import: %s" % name


@pytest.mark.parametrize("name", RETIRED_CORE_MODULES)
def test_c1_1_retired_board_core_module_not_importable(name):
    _ensure_board_on_path()
    dotted = "board_core.%s" % name
    sys.modules.pop(dotted, None)
    with pytest.raises(ModuleNotFoundError):
        importlib.import_module(dotted)


def test_c1_1_no_live_references_in_active_python_surface():
    """Active dev/CI surface (tools/board + tests) has no live import of the retired
    ``board_watch`` module or ``board_core.snapshot_safe``. Historical-evidence trees
    (docs/requirements-confirmation, apps/**/review-results) are frozen and not scanned."""
    offenders = []
    self_path = Path(__file__).resolve()
    for base in (BOARD_DIR, REPO / "tests"):
        for py in base.rglob("*.py"):
            if py.resolve() == self_path:
                continue
            for raw in py.read_text(encoding="utf-8", errors="replace").splitlines():
                line = raw.strip()
                if line.startswith(("import board_watch", "from board_watch")):
                    offenders.append("%s: %s" % (py.relative_to(REPO), line))
                elif line.startswith("from board_core import") and "snapshot_safe" in line:
                    offenders.append("%s: %s" % (py.relative_to(REPO), line))
    assert not offenders, "live references to retired modules: " + "; ".join(offenders)
