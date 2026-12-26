"""Differential parity for the guard: build real git repos, run the repo's
AUTHORITATIVE guard.ps1 and guard_cli.py on identical state + env, compare the
::error:: lines they emit.

Points at the committed .github/ai-dev-guard/guard.ps1 (never a vendored snapshot).
Covers the product-agnostic CORE scenarios the Python port implements (card binding,
version/CHANGELOG, protected paths, test-disable). The board-closeout and
Story-acceptance modes of guard.ps1 are intentionally NOT ported (they stay in the
authoritative PS1) and are therefore not asserted here. Needs pwsh (PowerShell 7).
Run: python parity_guard.py  (exit 0 = parity).
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PS1 = ROOT / ".github" / "ai-dev-guard" / "guard.ps1"
CLI = HERE / "guard_cli.py"

TASK = {"id": "T-1", "level": "Task", "title": "t", "status": "In Review", "light": "Yellow",
        "lightReason": "wip", "tdd": "Green", "scenarioIds": ["SC1"],
        "bdd": [{"id": "SC1", "title": "x", "status": "Green"}]}


def board(task_over=None):
    t = dict(TASK)
    if task_over:
        t.update(task_over)
    return json.dumps({"version": 1, "project": "P", "updatedAt": "2026-12-17T00:00:00Z",
                       "items": [t]}, ensure_ascii=False)


def base_files(**over):
    f = {
        "docs/board.json": board(),
        "scripts/check_added_test_disables.py": "import sys; sys.exit(0)\n",
        "CHANGELOG.md": "# changelog\n",
        "Cargo.toml": '[package]\nname = "x"\nversion = "1.0.0"\n',
        "package.json": '{"name":"x","version":"1.0.0"}\n',
        "src-tauri/tauri.conf.json": '{"version":"1.0.0"}\n',
    }
    f.update(over)
    return f


def _write(root, files):
    for rel, content in files.items():
        p = root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content, encoding="utf-8")


def _git(root, *args):
    subprocess.run(["git", *args], cwd=root, capture_output=True, text=True)


def build_repo(root, files, base_prev=None):
    _git(root, "init", "-q")
    _git(root, "config", "user.email", "t@t")
    _git(root, "config", "user.name", "t")
    base_sha = ""
    if base_prev is not None:
        _write(root, base_prev)
        _git(root, "add", "-A")
        _git(root, "commit", "-q", "-m", "base")
        base_sha = subprocess.run(["git", "rev-parse", "HEAD"], cwd=root,
                                  capture_output=True, text=True).stdout.strip()
        # clear tree to the new state
        for child in list(root.iterdir()):
            if child.name != ".git":
                shutil.rmtree(child) if child.is_dir() else child.unlink()
    _write(root, files)
    _git(root, "add", "-A")
    _git(root, "commit", "-q", "--allow-empty", "-m", "head")
    return base_sha


def errlines(text):
    return {m.group(1) for m in re.finditer(r"::error::(.*)", text)}


def run_ps(root, env):
    cmd = f"[Console]::OutputEncoding=[Text.Encoding]::UTF8; & '{PS1}'"
    r = subprocess.run(["pwsh", "-NoProfile", "-Command", cmd], cwd=root,
                       capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
    return errlines(r.stdout)


def run_py(root, env):
    env = {**env, "PYTHONUTF8": "1", "PYTHONIOENCODING": "utf-8"}
    r = subprocess.run(["python", str(CLI)], cwd=root,
                       capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
    return errlines(r.stdout)


SCENARIOS = [
    # name, files (working tree), base_prev (None => BASE empty), env-without-BASE
    ("clean_ok", base_files(), None, {"HEAD_REF": "feature/T-1-x"}),
    ("wrong_status", base_files(**{"docs/board.json": board({"status": "In Progress"})}), None,
     {"HEAD_REF": "feature/T-1-x"}),
    ("no_card", base_files(), None, {"HEAD_REF": "chore/x", "PR_TITLE": "nope"}),
    ("release_skips_card",
     base_files(**{"docs/board.json": board({"status": "In Progress"})}), None,
     {"HEAD_REF": "release/1.0.0"}),
    ("version_mismatch",
     base_files(**{"package.json": '{"name":"x","version":"1.0.1"}\n'}), None,
     {"HEAD_REF": "feature/T-1-x"}),
    ("protected_workflow",
     base_files(**{".github/workflows/ci.yml": "on: push\n"}), base_files(),
     {"HEAD_REF": "feature/T-1-x"}),
    ("feature_needs_label",
     base_files(**{"features/x.feature": "Feature: x\n"}), base_files(),
     {"HEAD_REF": "feature/T-1-x"}),
    ("release_bump_missing",
     base_files(**{"CHANGELOG.md": "# changelog\nnew\n"}), base_files(),
     {"HEAD_REF": "release/1.2.0"}),
]


def run() -> int:
    if not PS1.is_file():
        print(f"MISSING {PS1}")
        return 1
    fail = 0
    for name, files, base_prev, env_extra in SCENARIOS:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            base_sha = build_repo(root, files, base_prev)
            env = {**os.environ, "BASE_SHA": base_sha, "PR_TITLE": "", "HEAD_REF": "",
                   "PR_LABELS": "", "BOARD_PATH": "docs/board.json"}
            env.update(env_extra)
            ps = run_ps(root, env)
            py = run_py(root, env)
            if ps == py:
                print(f"OK   {name:22} ({len(py)} errs)")
            else:
                fail += 1
                print(f"DIFF {name}")
                for x in sorted(ps - py):
                    print(f"   PS-only: {x}")
                for x in sorted(py - ps):
                    print(f"   PY-only: {x}")
    print(f"\n{'GUARD PARITY PASS' if not fail else f'GUARD PARITY FAIL ({fail})'}")
    return 1 if fail else 0


if __name__ == "__main__":
    sys.exit(run())
