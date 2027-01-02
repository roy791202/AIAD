"""TDD port of validate-board.ps1 Test-Board / Test-BoardRole / Test-BoardBookkeeping.

Faithful to .github/ai-dev-guard/validate-board.ps1 (main). Case-sensitive enums,
first-30-error cap, deployment SemVer rules, cross-item scenarioIds, parentId.
"""

import pytest

from validate_board import (
    check_board,
    check_role,
    check_bookkeeping,
)


# ---- helpers to build minimal valid boards --------------------------------

def _board(*items, **root):
    d = {
        "version": 1,
        "project": "EluSlot",
        "updatedAt": "2026-12-17T00:00:00Z",
        "items": list(items),
    }
    d.update(root)
    return d


def _task(**over):
    it = {
        "id": "T-1",
        "level": "Task",
        "title": "do a thing",
        "status": "Todo",
        "light": "Gray",
    }
    it.update(over)
    return it


def _story(**over):
    it = {
        "id": "S-1",
        "level": "Story",
        "title": "a story",
        "status": "Todo",
        "light": "Gray",
    }
    it.update(over)
    return it


def _deploy(**over):
    it = {
        "id": "D-1",
        "level": "Deployment",
        "title": "ship it",
        "status": "Planned",
        "light": "Gray",
        "version": "v1.2.3",
        "releaseType": "Patch",
        "environment": "Dev",
    }
    it.update(over)
    return it


def _errs(d):
    return check_board(d)


# ---- NORMAL / happy path ---------------------------------------------------

def test_minimal_valid_board_has_no_errors():
    assert _errs(_board(_task())) == []


def test_valid_deployment_has_no_errors():
    assert _errs(_board(_deploy())) == []


# ---- root structural --------------------------------------------------------

def test_root_must_be_object():
    assert "根節點必須是物件" in check_board([])[0]


def test_version_must_be_1():
    assert any("version 必須是 1" in e for e in _errs(_board(_task(), version=2)))


def test_updatedAt_must_be_iso():
    assert any("updatedAt" in e for e in _errs(_board(_task(), updatedAt="not-a-date")))


def test_items_must_be_array():
    d = _board(_task())
    d["items"] = {}
    assert any("items 必須是陣列" in e for e in check_board(d))


# ---- item id / level / enums (case-sensitive) ------------------------------

def test_bad_id_format_is_rejected():
    assert any("id 格式錯誤" in e for e in _errs(_board(_task(id="T 1"))))


def test_duplicate_id_is_rejected():
    assert any("id 重複" in e for e in _errs(_board(_task(id="X"), _task(id="X"))))


def test_unknown_level_is_rejected():
    assert any("level 必須是" in e for e in _errs(_board(_task(level="task"))))  # lowercase


def test_unknown_status_is_rejected():
    assert any("status 必須是" in e for e in _errs(_board(_task(status="todo"))))


def test_unknown_light_is_rejected():
    assert any("light 必須是" in e for e in _errs(_board(_task(light="blue"))))


# ---- light coupling ---------------------------------------------------------

def test_yellow_requires_light_reason():
    assert any("lightReason" in e for e in _errs(_board(_task(light="Yellow"))))


def test_done_must_be_blue():
    assert any("Done 必須是藍燈" in e for e in _errs(_board(_task(status="Done", light="Green"))))


def test_blue_only_on_done():
    assert any("藍燈只能在 Done" in e for e in _errs(_board(_task(status="Todo", light="Blue"))))


# ---- estimate ---------------------------------------------------------------

def test_task_may_not_have_story_points():
    assert any("storyPoints" in e for e in _errs(_board(_task(estimate={"storyPoints": 3}))))


def test_story_may_not_have_hours():
    assert any("hours" in e for e in _errs(_board(_story(estimate={"hours": 3}))))


# ---- bdd + story acceptance -------------------------------------------------

def test_story_in_review_requires_bdd_or_acceptance():
    assert any("必須有 BDD 情境" in e for e in _errs(_board(_story(status="In Review", light="Yellow", lightReason="wip"))))


def test_story_in_review_bdd_must_all_be_green():
    it = _story(status="In Review", light="Yellow", lightReason="wip",
                bdd=[{"id": "SC1", "title": "x", "status": "Red"}])
    assert any("必須全部 Green" in e for e in _errs(_board(it)))


def test_bdd_scenario_bad_id_rejected():
    it = _task(bdd=[{"id": "bad id", "title": "x", "status": "None"}])
    assert any("id 格式錯誤" in e for e in _errs(_board(it)))


# ---- cross-item scenarioIds + tdd ------------------------------------------

def test_scenarioid_must_resolve():
    it = _task(scenarioIds=["NOPE"])
    assert any("不存在" in e for e in _errs(_board(it)))


def test_tdd_green_requires_green_scenario():
    holder = _story(id="S-9", bdd=[{"id": "SC9", "title": "x", "status": "Red"}])
    task = _task(id="T-9", tdd="Green", scenarioIds=["SC9"])
    assert any("不是 Green" in e for e in _errs(_board(holder, task)))


def test_tdd_green_with_green_scenario_ok():
    holder = _story(id="S-9", bdd=[{"id": "SC9", "title": "x", "status": "Green"}])
    task = _task(id="T-9", tdd="Green", scenarioIds=["SC9"])
    assert _errs(_board(holder, task)) == []


# ---- deployment rules -------------------------------------------------------

def test_deploy_bad_semver_rejected():
    assert any("SemVer" in e for e in _errs(_board(_deploy(version="1.2"))))


def test_deploy_prod_requires_rollback_and_approver():
    it = _deploy(environment="Prod")
    es = _errs(_board(it))
    assert any("rollbackPlan" in e for e in es)
    assert any("approvedBy" in e for e in es)


def test_deploy_approver_may_not_be_dev_agent():
    it = _deploy(environment="Prod", rollbackPlan="roll back", approvedBy="dev-agent")
    assert any("approvedBy 不可以是開發代理" in e for e in _errs(_board(it)))


def test_deploy_released_must_be_blue():
    it = _deploy(status="Released", light="Green", version="v1.2.3", releaseType="Patch")
    assert any("Released 必須是藍燈" in e for e in _errs(_board(it)))


def test_deploy_rc_requires_prerelease_version():
    it = _deploy(releaseType="RC", version="v1.2.3")
    assert any("releaseType 必須是 RC" in e for e in _errs(_board(it)))


def test_deploy_hotfix_requires_patch_gt_zero():
    it = _deploy(releaseType="Hotfix", version="v1.2.0")
    assert any("Hotfix" in e for e in _errs(_board(it)))


def test_duplicate_version_env_rejected():
    a = _deploy(id="D-1", version="v1.2.3", environment="Dev")
    b = _deploy(id="D-2", version="v1.2.3", environment="Dev")
    assert any("重複" in e for e in _errs(_board(a, b)))


# ---- parentId ---------------------------------------------------------------

def test_parent_id_must_resolve():
    assert any("parentId" in e and "不存在" in e for e in _errs(_board(_task(parentId="GHOST"))))


def test_parent_id_resolves_ok():
    parent = _story(id="S-P")
    child = _task(id="T-C", parentId="S-P")
    assert _errs(_board(parent, child)) == []


# ---- error cap --------------------------------------------------------------

def test_errors_capped_at_30():
    many = [_task(id=f"T{i}", level="nope") for i in range(40)]
    assert len(_errs(_board(*many))) <= 30


# ---- role check -------------------------------------------------------------

def test_dev_agent_may_not_move_to_done():
    old = _board(_task(id="T-1", status="In Review", light="Yellow", lightReason="w"))
    new = _board(_task(id="T-1", status="Done", light="Blue"))
    assert any("不可把卡片移到 Done" in e for e in check_role(old, new, "dev-agent"))


def test_dev_agent_may_not_set_blue():
    old = _board(_task(id="T-1", status="Todo", light="Gray"))
    new = _board(_task(id="T-1", status="Todo", light="Blue"))
    assert any("不可設定藍燈" in e for e in check_role(old, new, "dev-agent"))


def test_non_dev_role_passes_role_check():
    old = _board(_task(id="T-1", status="Todo", light="Gray"))
    new = _board(_task(id="T-1", status="Done", light="Blue"))
    assert check_role(old, new, "owner") == []


# ---- bookkeeping check ------------------------------------------------------

def test_status_change_requires_updatedAt_bump():
    old = _board(_task(id="T-1", status="Todo", light="Gray", updatedAt="2026-12-17T00:00:00Z",
                       history=[{"at": "2026-12-17T00:00:00Z"}]))
    new = _board(_task(id="T-1", status="In Progress", light="Gray", updatedAt="2026-12-17T00:00:00Z",
                       history=[{"at": "2026-12-17T00:00:00Z"}]))
    assert any("updatedAt 沒更新" in e for e in check_bookkeeping(old, new))


def test_status_change_requires_history_append():
    old = _board(_task(id="T-1", status="Todo", light="Gray", updatedAt="2026-12-17T00:00:00Z",
                       history=[{"at": "2026-12-17T00:00:00Z"}]))
    new = _board(_task(id="T-1", status="In Progress", light="Gray", updatedAt="2026-12-17T01:00:00Z",
                       history=[{"at": "2026-12-17T00:00:00Z"}]))
    assert any("history 沒有追加" in e for e in check_bookkeeping(old, new))


def test_clean_bookkeeping_passes():
    old = _board(_task(id="T-1", status="Todo", light="Gray", updatedAt="2026-12-17T00:00:00Z",
                       history=[{"at": "2026-12-17T00:00:00Z"}]))
    new = _board(_task(id="T-1", status="In Progress", light="Gray", updatedAt="2026-12-17T01:00:00Z",
                       history=[{"at": "2026-12-17T00:00:00Z"}, {"at": "2026-12-17T01:00:00Z"}]))
    assert check_bookkeeping(old, new) == []
