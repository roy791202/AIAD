"""Check UI/UX parameter confirmation sheets and their use in ui-parameters.md.

Sheets: docs/requirements-confirmation/ui-parameters/B<n>-*.json (see README.md there).
Rules:
  - each sheet is well formed; APPROVED sheets have every item decided and a non-blank approvedBy;
  - a ui-parameters.md line that says 已核准 and cites UIP-Bn-NN must point to an item whose
    sheet is APPROVED and whose decision is approve or modify.

Usage:
  python tools/ui_params/check_confirmations.py [--root <repo>]   # exit 1 on any error
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

SHEET_DIR = Path("docs") / "requirements-confirmation" / "ui-parameters"
DOC_PATH = Path(".agents") / "skills" / "ai-dev-product-tests" / "references" / "ui-parameters.md"
STATUSES = ("DRAFT", "APPROVED")
DECISIONS = ("approve", "modify", "defer", "drop")
CURRENT_KEYS = ("default", "min", "max", "outOfRange", "source")
ITEM_KEYS = ("id", "rules", "param", "component", "type", "unit", "current",
             "resolvesConflict", "decision", "target", "reason")
FILE_RE = re.compile(r"^(B\d+)-[a-z0-9-]+\.json$")
UIP_RE = re.compile(r"UIP-(B\d+)-\d{2}")
APPROVED_WORD = "已核准"
# Same rule as IsDevAgent in .github/ai-dev-guard/validate-board.ps1.
DEV_AGENT_RE = re.compile(r"dev[-_ ]?agent|開發代理|開發者", re.IGNORECASE)


def _filled(value: object) -> bool:
    return isinstance(value, str) and bool(value.strip())


def sheet_errors(sheet: object, file_name: str) -> list[str]:
    errs: list[str] = []
    m = FILE_RE.match(file_name)
    if not m:
        return [f"{file_name}: 檔名要是 B<n>-<名稱>.json"]
    if not isinstance(sheet, dict):
        return [f"{file_name}: 最外層必須是 JSON 物件"]
    batch = m.group(1)
    if sheet.get("batch") != batch:
        errs.append(f"{file_name}: batch 欄位應為 {batch}")
    status = sheet.get("status")
    if status not in STATUSES:
        errs.append(f"{file_name}: status 只能是 {'/'.join(STATUSES)}")
    items = sheet.get("items")
    if not isinstance(items, list) or not items:
        return errs + [f"{file_name}: items 必須是非空陣列"]
    id_re = re.compile(rf"^UIP-{batch}-\d{{2}}$")
    seen: set[str] = set()
    for pos, it in enumerate(items, 1):
        if not isinstance(it, dict):
            errs.append(f"{file_name}: items 第 {pos} 項必須是 JSON 物件")
            continue
        iid = it.get("id", "?")
        where = f"{file_name}:{iid}"
        missing = [k for k in ITEM_KEYS if k not in it]
        if missing:
            errs.append(f"{where}: 缺少欄位 {', '.join(missing)}")
            continue
        if not id_re.match(str(iid)):
            errs.append(f"{where}: id 要是 UIP-{batch}-NN")
        if iid in seen:
            errs.append(f"{where}: id 重複")
        seen.add(iid)
        cur = it["current"]
        if not isinstance(cur, dict) or any(k not in cur for k in CURRENT_KEYS):
            errs.append(f"{where}: current 要有 {', '.join(CURRENT_KEYS)}")
        decision = it["decision"]
        if decision is not None and decision not in DECISIONS:
            errs.append(f"{where}: decision 只能是 null 或 {'/'.join(DECISIONS)}")
        if decision == "modify" and not it["target"]:
            errs.append(f"{where}: modify 必須填 target")
        if decision != "modify" and it["target"] is not None:
            errs.append(f"{where}: 只有 modify 可以填 target")
        if status == "APPROVED" and decision is None:
            errs.append(f"{where}: APPROVED 批次的每一列都要有 decision")
    if status == "APPROVED":
        who = sheet.get("approvedBy")
        if not _filled(who):
            errs.append(f"{file_name}: APPROVED 批次要有 approvedBy（Owner）")
        elif DEV_AGENT_RE.search(who):
            errs.append(f"{file_name}: approvedBy 不可以是開發代理（{who}）")
        if not _filled(sheet.get("approvedAt")):
            errs.append(f"{file_name}: APPROVED 批次要有 approvedAt")
    return errs


def doc_errors(doc_text: str, sheets: dict[str, dict]) -> list[str]:
    index: dict[str, tuple[str, str | None]] = {}
    for sheet in sheets.values():
        items = sheet.get("items") if isinstance(sheet, dict) else None
        for it in items if isinstance(items, list) else []:
            if isinstance(it, dict):
                index[it.get("id")] = (sheet.get("status"), it.get("decision"))
    errs: list[str] = []
    for n, line in enumerate(doc_text.splitlines(), 1):
        if APPROVED_WORD not in line:
            continue
        for m in UIP_RE.finditer(line):
            uid = m.group(0)
            if uid not in index:
                errs.append(f"ui-parameters.md:{n}: {uid} 不在任何確認表")
                continue
            status, decision = index[uid]
            if status != "APPROVED" or decision not in ("approve", "modify"):
                errs.append(f"ui-parameters.md:{n}: {uid} 標已核准，但確認表是 {status}／{decision}")
    return errs


def run(root: Path) -> list[str]:
    errs: list[str] = []
    sheets: dict[str, dict] = {}
    sheet_dir = root / SHEET_DIR
    for path in sorted(sheet_dir.glob("B*.json")):
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            errs.append(f"{path.name}: 無法讀取 JSON（{exc}）")
            continue
        errs += sheet_errors(data, path.name)
        if isinstance(data, dict):
            sheets[str(data.get("batch"))] = data
    doc = root / DOC_PATH
    try:
        doc_text = doc.read_text(encoding="utf-8")
    except OSError as exc:
        return errs + [f"{DOC_PATH.as_posix()}: 無法讀取（{exc}）"]
    return errs + doc_errors(doc_text, sheets)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2],
                        help="repo 根目錄（預設為本檔往上兩層）")
    args = parser.parse_args(argv)
    errs = run(args.root)
    for e in errs:
        print(f"ERROR {e}")
    print(f"ui-params confirmations: {'FAIL' if errs else 'OK'} ({len(errs)} error(s))")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
