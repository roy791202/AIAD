"""Adapter (I/O ring) for the guard core — cross-platform Python equivalent of
guard.ps1's gathering. Reads env BOARD_PATH/BASE_SHA/PR_TITLE/HEAD_REF/PR_LABELS,
runs git/the test-disable script/version extraction, then calls evaluate_guard.
Prints ::error:: / ::warning:: and exits 1 on any error. Faithful to guard.ps1.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path

from guard_core import GuardContext, evaluate_guard
from factory_config import load_factory_config

_PKG_VER = re.compile(r'(?ms)^\[package\][^\[]*?^version\s*=\s*"([^"]+)"')
_JSON_VER = re.compile(r'"version"\s*:\s*"([^"]+)"')


def _git(args):
    r = subprocess.run(["git", *args], capture_output=True, text=True, encoding="utf-8", errors="replace")
    return None if r.returncode != 0 else r.stdout.rstrip("\n")


def _show(rev, path):
    return _git(["show", f"{rev}:{path}"]) if rev else None


def _read(path):
    p = Path(path)
    return p.read_text(encoding="utf-8") if p.exists() else None


def _board_json(text):
    return json.loads(text) if text else None


def _get_versions(rev):
    v = {}
    for c in ("src-tauri/Cargo.toml", "Cargo.toml"):
        t = _show(rev, c) if rev else _read(c)
        if t:
            m = _PKG_VER.search(t)
            if m:
                v[c] = m.group(1)
                break
    t = _show(rev, "package.json") if rev else _read("package.json")
    if t:
        m = _JSON_VER.search(t)
        if m:
            v["package.json"] = m.group(1)
    for c in ("src-tauri/tauri.conf.json", "tauri.conf.json"):
        t = _show(rev, c) if rev else _read(c)
        if t:
            m = _JSON_VER.search(t)
            if m:
                v[c] = m.group(1)
                break
    return v


def main():
    cfg = load_factory_config(Path(".ai-dev/factory-config.v1.json"))
    board_path = os.environ.get("BOARD_PATH") or cfg.board_source
    base = os.environ.get("BASE_SHA", "")
    title = os.environ.get("PR_TITLE", "")
    ref = os.environ.get("HEAD_REF", "")
    labels = tuple(x for x in (s.strip() for s in os.environ.get("PR_LABELS", "").split(",")) if x)

    io_errors: list[str] = []
    board = None
    if not Path(board_path).exists():
        io_errors.append(f"找不到 {board_path}（可用 BOARD_PATH 指定）")
    else:
        try:
            board = _board_json(_read(board_path))
        except Exception as ex:  # noqa: BLE001 - mirror PS catch
            io_errors.append(f"{board_path} 無法解析：{ex}")

    base_board = None
    if base:
        try:
            base_board = _board_json(_show(base, board_path))
        except Exception:  # noqa: BLE001
            base_board = None

    changed = ()
    if base:
        diff = _git(["diff", "--name-only", f"{base}...HEAD"])
        changed = tuple(x for x in (diff or "").split("\n") if x)

    disable_ok, disable_out = True, ""
    if base:
        r = subprocess.run(["python", "scripts/check_added_test_disables.py", "--base", base],
                           capture_output=True, text=True, encoding="utf-8", errors="replace")
        disable_ok = r.returncode == 0
        disable_out = (r.stdout + r.stderr).strip()

    ctx = GuardContext(
        board=board, base_board=base_board, title=title, ref=ref, labels=labels,
        changed=changed, base_sha=base, test_disable_ok=disable_ok, test_disable_output=disable_out,
        versions_now=_get_versions(""), versions_base=_get_versions(base), board_path=board_path,
    )
    res = evaluate_guard(ctx, cfg)
    errors = io_errors + list(res.errors)
    for e in errors:
        print(f"::error::{e}")
    for w in res.warnings:
        print(f"::warning::{w}")
    if errors:
        print(f"AI Dev Guard 未通過：{len(errors)} 項")
        sys.exit(1)
    print("AI Dev Guard 通過")
    sys.exit(0)


if __name__ == "__main__":
    main()
