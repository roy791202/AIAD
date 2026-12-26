"""The thin factory contract (L2 design).

A single read-only declaration of the product-specific assumptions the guard
needs: where the board lives, how branches/PR titles encode the card id, and
which paths are protected by which label. Zero policy logic — the guard core
reads a FactoryConfig instead of hardcoded constants, so one product becomes
one config file instead of a code fork.

Loading is LAZY: we validate the config's own fields, but never check that
board.source actually exists (that is the adapter/validate's job).
"""

from __future__ import annotations

import json
import re
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Optional

PR_ID_MODES = ("boundary", "contains", "prefix")

# Faithful defaults — reproduce guard.ps1's hardcoded behaviour exactly.
_DEF_FEATURE = "feature/{id}-"
_DEF_RELEASE = r"^(release|hotfix)/"
_DEF_PROTECTED = (
    (r"\.feature$", "spec-change",
     "修改了 BDD 情境（{files}），需要核准者加上 "
     "spec-change 標籤，並經 CODEOWNERS 審查"),
    (r"^(\.ai-hooks/|\.githooks/|\.github/workflows/|\.github/ai-dev-guard/|\.cursor/hooks\.json$|\.claude/settings)", "guard-change",
     "修改了強制機制檔案（{files}），需要 guard-change "
     "標籤與 CODEOWNERS 審查"),
)


class FactoryConfigError(Exception):
    """The config file is itself invalid (missing field, bad regex, bad enum)."""


@dataclass(frozen=True)
class ProtectedPath:
    pattern: str   # regex matched against each changed path
    label: str     # label that must be present when a match is found
    message: str   # format string taking {files}


@dataclass(frozen=True)
class FactoryConfig:
    board_source: str
    feature_prefix: str
    release_pattern: str
    pr_id_match: str
    name_token: str
    protected_paths: tuple


def _compile_or_raise(pattern, where):
    try:
        re.compile(pattern)
    except re.error as ex:
        raise FactoryConfigError(f"{where} 不是合法的 regex：{pattern}（{ex}）")


def config_from_mapping(raw: Mapping) -> FactoryConfig:
    if not isinstance(raw, Mapping):
        raise FactoryConfigError("factory-config 根節點必須是物件")
    board = raw.get("board") or {}
    branch = raw.get("branch") or {}
    pr = raw.get("pr") or {}
    identity = raw.get("identity") or {}

    board_source = board.get("source", "docs/board.json")
    feature_prefix = branch.get("feature_prefix", _DEF_FEATURE)
    release_pattern = branch.get("release_pattern", _DEF_RELEASE)
    pr_id_match = pr.get("id_match", "boundary")
    name_token = identity.get("name_token", "")

    if not isinstance(board_source, str) or not board_source:
        raise FactoryConfigError("board.source 必須是非空字串")
    if "{id}" not in feature_prefix:
        raise FactoryConfigError("branch.feature_prefix 必須含 {id} 佔位符")
    _compile_or_raise(release_pattern, "branch.release_pattern")
    if pr_id_match not in PR_ID_MODES:
        raise FactoryConfigError("pr.id_match 必須是 " + "/".join(PR_ID_MODES))

    raw_pp = raw.get("protected_paths")
    if raw_pp is None:
        protected = tuple(ProtectedPath(p, l, m) for p, l, m in _DEF_PROTECTED)
    else:
        if not isinstance(raw_pp, list):
            raise FactoryConfigError("protected_paths 必須是陣列")
        items = []
        for i, pp in enumerate(raw_pp):
            if not isinstance(pp, Mapping) or not pp.get("pattern") or not pp.get("label"):
                raise FactoryConfigError(f"protected_paths[{i}] 必須有 pattern 與 label")
            _compile_or_raise(pp["pattern"], f"protected_paths[{i}].pattern")
            msg = pp.get("message", "修改了受保護檔案（{files}），需要 "
                                     + pp["label"] + " 標籤")
            items.append(ProtectedPath(pp["pattern"], pp["label"], msg))
        protected = tuple(items)

    return FactoryConfig(board_source, feature_prefix, release_pattern, pr_id_match, name_token, protected)


def default_config() -> FactoryConfig:
    return config_from_mapping({})


def load_factory_config(path: Optional[Path]) -> FactoryConfig:
    """Load + validate + freeze. Lazy: does not touch board.source.

    A missing config file falls back to the faithful defaults, so a product that
    has not written one still gets guard.ps1's original behaviour.
    """
    if path is None or not Path(path).exists():
        return default_config()
    try:
        raw = json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as ex:
        raise FactoryConfigError(f"無法讀取 factory-config：{ex}")
    return config_from_mapping(raw)
