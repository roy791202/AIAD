"""S-BOARD-LIVE-JSON-02 — built-in defaults and verify tools use docs/board.json.

TDD packet: docs/product-plan/board-live-json/06-tdd.md §5. Static checks only;
does not run seed_default_data.main() (it writes %LOCALAPPDATA% settings).
"""
from __future__ import annotations

import importlib.util
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "apps" / "sgenaxis-desktop" / "ui"
SEED = ROOT / "tools" / "verify" / "seed_default_data.py"
BRIDGE = ROOT / "tools" / "harness" / "portable" / "mock_tauri_bridge.js"
FIXTURE_BOARD = ROOT / "fixtures" / "sgenaxis-verify-default" / "board.json"
OLD_DEFAULT = "docs/PROJECT-BOARD.html"


def test_s_board_live_json_02_8_ui_defaults_are_board_json():
    app_js = (UI / "app.js").read_text(encoding="utf-8")
    index_html = (UI / "index.html").read_text(encoding="utf-8")
    assert OLD_DEFAULT not in app_js
    assert OLD_DEFAULT not in index_html
    m = re.search(r'id="board-path-input"[^>]*value="([^"]*)"', index_html)
    assert m, "board-path-input missing"
    assert m.group(1) == "docs/board.json"
    assert app_js.count('"docs/board.json"') >= 5


def test_s_board_live_json_02_9_seed_tool_uses_board_json_fixture():
    spec = importlib.util.spec_from_file_location("seed_default_data", SEED)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    assert mod.BOARD.name == "board.json"
    assert mod.BOARD.resolve() == FIXTURE_BOARD.resolve()
    doc = json.loads(FIXTURE_BOARD.read_text(encoding="utf-8"))
    assert isinstance(doc.get("items"), list) and doc["items"], "fixture needs items"
    for item in doc["items"]:
        assert isinstance(item.get("id"), str) and item["id"].strip()
        assert "light" in item


def test_s_board_live_json_02_9_mock_bridge_reports_board_json():
    text = BRIDGE.read_text(encoding="utf-8")
    assert 'board_path: "docs/board.json"' in text
    assert "PROJECT-BOARD.html" not in text
