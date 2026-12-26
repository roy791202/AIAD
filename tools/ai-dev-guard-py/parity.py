"""Differential parity: run the repo's AUTHORITATIVE validate-board.ps1 and the
Python port on the same fixtures, compare error sets. Proves the port matches the
PowerShell source that actually ships.

Points at the committed .github/ai-dev-guard/validate-board.ps1 (never a vendored
snapshot). Needs pwsh (PowerShell 7). Run: python parity.py  (exit 0 = parity).
"""
import json
import subprocess
import sys
import tempfile
from pathlib import Path

from validate_board import check_board

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PS1 = ROOT / ".github" / "ai-dev-guard" / "validate-board.ps1"


def ps_errors(board, fix):
    fix.write_text(json.dumps(board, ensure_ascii=False), encoding="utf-8")
    cmd = (
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; "
        f"& '{PS1}' -Path '{fix}' -AsJson"
    )
    out = subprocess.run(
        ["pwsh", "-NoProfile", "-Command", cmd],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
    ).stdout.strip()
    if not out:
        return []
    val = json.loads(out)
    if isinstance(val, str):
        val = [val]
    return list(val)


def _b(*items, **root):
    d = {"version": 1, "project": "P", "updatedAt": "2026-12-17T00:00:00Z", "items": list(items)}
    d.update(root)
    return d


def _t(**o):
    it = {"id": "T-1", "level": "Task", "title": "t", "status": "Todo", "light": "Gray"}
    it.update(o)
    return it


def _d(**o):
    it = {"id": "D-1", "level": "Deployment", "title": "d", "status": "Planned",
          "light": "Gray", "version": "v1.2.3", "releaseType": "Patch", "environment": "Dev"}
    it.update(o)
    return it


def _s(**o):
    it = {"id": "S-1", "level": "Story", "title": "s", "status": "Todo", "light": "Gray"}
    it.update(o)
    return it


FIXTURES = {
    "valid_task": _b(_t()),
    "valid_deploy": _b(_d()),
    "version_badid_doneGreen_yellow": _b(_t(id="b d", status="Done", light="Yellow"), version=2),
    "prod_missing": _b(_d(environment="Prod", approvedBy="dev-agent")),
    "cross_scenario": _b(
        _s(id="S-9", bdd=[{"id": "SC9", "title": "x", "status": "Red"}]),
        _t(id="T-9", tdd="Green", scenarioIds=["SC9", "GONE"]),
    ),
    "semver_monotonic": _b(
        _d(id="D-1", version="v1.0.0", releaseType="Minor", environment="Dev"),
        _d(id="D-2", version="v1.0.5", releaseType="Minor", environment="Dev"),
    ),
    "dup_version_env": _b(
        _d(id="D-1", version="v1.2.3", environment="Dev"),
        _d(id="D-2", version="v1.2.3", environment="Dev"),
    ),
    "story_bdd_not_green": _b(_s(status="In Review", light="Yellow", lightReason="w",
                                 bdd=[{"id": "A", "title": "x", "status": "Red"}])),
    "parent_ghost": _b(_t(parentId="GHOST")),
    "rc_mismatch": _b(_d(releaseType="RC", version="v1.2.3")),
    "hotfix_patch0": _b(_d(releaseType="Hotfix", version="v1.2.0")),
    "released_not_blue": _b(_d(status="Released", light="Green")),
}


def run() -> int:
    if not PS1.is_file():
        print(f"MISSING {PS1}")
        return 1
    fail = 0
    with tempfile.TemporaryDirectory() as td:
        fix = Path(td) / "_fix.json"
        for name, board in FIXTURES.items():
            ps = set(ps_errors(board, fix))
            py = set(check_board(board))
            if ps == py:
                print(f"OK   {name:28} ({len(py)} errs)")
            else:
                fail += 1
                print(f"DIFF {name}")
                for x in sorted(ps - py):
                    print(f"   PS-only: {x}")
                for x in sorted(py - ps):
                    print(f"   PY-only: {x}")
    print(f"\n{'PARITY PASS' if not fail else f'PARITY FAIL ({fail} fixtures differ)'}")
    return 1 if fail else 0


if __name__ == "__main__":
    sys.exit(run())
