"""Pure decision core of the CI guard, faithful to guard.ps1 (.github/ai-dev-guard).

All I/O (env, git, file reads, the test-disable subprocess, version extraction) is
gathered by the adapter and handed in as a GuardContext. This function is pure and
deterministic, so it can be unit-tested and diff-tested against the PowerShell source.
"""

from __future__ import annotations

import json
import re
from collections.abc import Mapping
from dataclasses import dataclass, field
from typing import Optional

from validate_board import check_board, check_bookkeeping, is_obj, is_arr
from factory_config import FactoryConfig, default_config

_CHANGELOG = re.compile(r"(^|/)CHANGELOG\.md$")


@dataclass(frozen=True)
class GuardContext:
    board: Optional[Mapping]
    base_board: Optional[Mapping]
    title: str
    ref: str
    labels: tuple
    changed: tuple
    base_sha: str
    test_disable_ok: bool
    test_disable_output: str
    versions_now: Mapping
    versions_base: Mapping
    board_path: str = "docs/board.json"


@dataclass(frozen=True)
class GuardResult:
    errors: tuple = ()
    warnings: tuple = ()
    card_id: Optional[str] = None
    is_release: bool = False

    @property
    def passed(self) -> bool:
        return not self.errors


def _tasks(board):
    return [it for it in board["items"] if is_obj(it) and it.get("level") == "Task"]


def _match_branch(ref, tid, cfg):
    return ref.lower().startswith(cfg.feature_prefix.format(id=tid).lower())


def _match_title(title, tid, cfg):
    if cfg.pr_id_match == "contains":
        return tid.lower() in title.lower()
    if cfg.pr_id_match == "prefix":
        return title.lower().startswith(tid.lower())
    pat = r"(^|[\s\[(,/:])" + re.escape(tid) + r"([\s\]),/:]|$)"
    return re.search(pat, title, re.IGNORECASE) is not None


def evaluate_guard(ctx: GuardContext, cfg: "FactoryConfig | None" = None) -> GuardResult:
    cfg = cfg or default_config()
    errs: list[str] = []
    warns: list[str] = []
    card_id = None
    is_release = re.match(cfg.release_pattern, ctx.ref) is not None
    d = ctx.board

    # 1) board.json rules + bookkeeping (delegated to the validator)
    if d is not None:
        for x in check_board(d):
            errs.append(f"{ctx.board_path}：{x}")
        if ctx.base_board is not None:
            for x in check_bookkeeping(ctx.base_board, d):
                errs.append(f"{ctx.board_path}：{x}")

    # 2) PR -> Task card
    if d is not None and not is_release:
        tasks = _tasks(d)
        card = next((t for t in tasks if _match_branch(ctx.ref, t.get("id", ""), cfg)), None)
        if card is None:
            card = next((t for t in tasks if _match_title(ctx.title, t.get("id", ""), cfg)), None)
        if card is None:
            errs.append(
                "PR 沒有對應的 Task 卡片：分支要叫 "
                "feature/<task-id>-<slug>，或 PR 標題要包含 Task ID"
                "（Story 驗收 PR 則標題要包含 Story ID；"
                f"目前分支 {ctx.ref}）"
            )
        else:
            card_id = card["id"]
            if card.get("status") != "In Review":
                errs.append(f"{card_id} 的狀態是 {card.get('status')}，PR 送審時必須是 In Review"
                            "（結案 PR 需由 Owner 加 board-closeout 標籤）")
            if card.get("tdd") != "Green":
                errs.append(f"{card_id} 的 TDD 不是 Green")
            sc = {}
            for it in d["items"]:
                if is_obj(it) and is_arr(it.get("bdd")):
                    for s in it["bdd"]:
                        if is_obj(s):
                            sc[str(s.get("id"))] = s.get("status")
            sids = card.get("scenarioIds") or []
            for s in sids:
                if s and sc.get(str(s)) != "Green":
                    errs.append(f"{card_id} 涵蓋的 BDD 情境 {s} 不是 Green")
            if not len(sids):
                warns.append(f"{card_id} 沒有列出 scenarioIds")

    # 3) changed files -> protected-path labels (from the contract)
    changed = list(ctx.changed)
    for pp in cfg.protected_paths:
        hit = [c for c in changed if re.search(pp.pattern, c)]
        if hit and pp.label not in ctx.labels:
            errs.append(pp.message.format(files="、".join(hit)))

    # 4) no newly disabled tests (result gathered by the adapter)
    if ctx.base_sha and not ctx.test_disable_ok:
        errs.append("測試停用檢查失敗：" + ctx.test_disable_output)

    # 5) version consistency + release/deploy CHANGELOG & bump
    deploy_changed = _deploy_changed(ctx.base_board, d) if ctx.base_sha else False
    now = dict(ctx.versions_now)
    if len({*now.values()}) > 1:
        errs.append("版本號不一致：" + "、".join(f"{k}={v}" for k, v in now.items()))
    if is_release or deploy_changed:
        if not any(_CHANGELOG.search(c) for c in changed):
            errs.append("這是發版／佈署相關的 PR，必須更新 CHANGELOG.md")
        if ctx.base_sha and now:
            was = list(ctx.versions_base.values())
            a = was[0] if was else None
            b = list(now.values())[0]
            if a and b and a == b:
                errs.append(f"發版 PR 必須升版號（目前仍是 {b}）")

    return GuardResult(tuple(errs), tuple(warns), card_id, is_release)


def _deploy_changed(base_board, head_board):
    if head_board is None:
        return False
    old = {}
    if base_board is not None:
        for it in base_board.get("items", []):
            if is_obj(it) and it.get("level") == "Deployment":
                old[str(it.get("id"))] = json.dumps(it, sort_keys=True, ensure_ascii=False)
    for it in head_board.get("items", []):
        if is_obj(it) and it.get("level") == "Deployment":
            if old.get(str(it.get("id"))) != json.dumps(it, sort_keys=True, ensure_ascii=False):
                return True
    return False
