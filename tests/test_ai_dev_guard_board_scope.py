"""PD-GUARD-BOARD-SCOPE-01: a Task PR changes only the board cards that belong to it.

Runs the real ``guard.ps1`` in throwaway repositories, like
``test_ai_dev_guard_closeout.py``, whose fixture it shares. Every rule has a change
that passes and one that is refused, with the card and the field in the message.
"""

from __future__ import annotations

import json
from collections.abc import Callable
from pathlib import Path

import pytest

import test_ai_dev_guard_closeout as closeout
from test_ai_dev_guard_closeout import BOARD, OTHER, T0, T1, T2, TASK, repo  # noqa: F401  (fixture)

EPIC = "PD-E-01"
PARENT, FAR, ALIEN = "PD-S-10", "PD-S-20", "PD-S-30"  # Stories: of the Task, with one of its scenarios, neither
TODO, CLOSED, NEW, RELEASE = "PD-T-03", "PD-T-04", "PD-T-90", "PD-D-01"
TITLE = f"feat: work [{TASK}]"
SPEC, EVIDENCE = "spec-change", "story-evidence"
T3 = "2026-11-26T10:00:00+08:00"

Change = Callable[[dict], None]


def _scenario(scenario_id: str, status: str = "None", **fields: object) -> dict:
    return {"id": scenario_id, "title": f"scenario {scenario_id}", "status": status, **fields}


def _story(card_id: str, *bdd: dict) -> dict:
    card = closeout._task(card_id, "Story")
    card.update(parentId=EPIC, status="Backlog", light="Gray", tdd="None", ci="None", bdd=list(bdd))
    for name in ("prUrl", "startedAt"):
        del card[name]
    return card


def _todo(card_id: str) -> dict:
    """A card that nobody has started."""
    return {
        "id": card_id, "level": "Task", "title": card_id, "parentId": PARENT, "status": "Backlog",
        "light": "Gray", "createdAt": T0, "updatedAt": T1, "tdd": "None", "ci": "None",
        "estimate": {"hours": 2}, "scenarioIds": [], "notes": [], "history": [],
    }


def _release() -> dict:
    return {
        "id": RELEASE, "level": "Deployment", "title": "v1.0.0-rc.1", "parentId": EPIC, "status": "Planned",
        "light": "Gray", "createdAt": T0, "updatedAt": T1, "version": "v1.0.0-rc.1", "releaseType": "RC",
        "environment": "Staging", "notes": [{"at": T1, "by": "dev-agent", "text": "planned"}],
    }


def _base() -> dict:
    """Base board of a Task that is being worked on and covers A-1, A-2 and, in another Story, B-1."""
    task = closeout._task(TASK)
    task.update(parentId=PARENT, status="In Progress", light="Gray", tdd="Red", ci="None",
                scenarioIds=["A-1", "A-2", "B-1"])
    del task["prUrl"]
    closed = closeout._close({"items": [closeout._task(CLOSED)]}, CLOSED)["items"][0]
    return {
        "version": 1, "project": "fixture", "updatedAt": T1, "migration": {"source": "x"},
        "items": [
            closeout._epic(), task, closeout._task(OTHER), _todo(TODO), closed, _release(),
            _story(PARENT, _scenario("A-1"), _scenario("A-2", "Red", tests=["one", "two"]), _scenario("A-3")),
            _story(FAR, _scenario("B-1"), _scenario("B-2")),
            _story(ALIEN, _scenario("C-1", "Red", tests=["old"])),
        ],
    }


def _in_review(board: dict) -> dict:
    """What every PR of a Task does to its own card."""
    card = closeout._card(board, TASK)
    card.update(status="In Review", light="Green", tdd="Green", ci="Pending", updatedAt=T2, startedAt=T1,
                lightReason="READY_FOR_TDD", prUrl="https://github.com/example/repo/pull/2")
    card["notes"].append({"at": T2, "by": "dev-agent", "text": "READY_FOR_TDD"})
    card["history"].append({"at": T2, "from": "In Progress", "to": "In Review", "by": "dev-agent"})
    _bdd(board, PARENT, "A-1")["status"] = "Red"
    _bdd(board, FAR, "B-1")["status"] = "Red"
    return board


def _bdd(board: dict, card_id: str, scenario_id: str) -> dict:
    return next(s for s in closeout._card(board, card_id)["bdd"] if s["id"] == scenario_id)


def _note(board: dict, card_id: str) -> None:
    card = closeout._card(board, card_id)
    card["notes"].append({"at": T2, "by": "dev-agent", "text": "see the PR"})
    card["updatedAt"] = T2


def _set(card_id: str, **fields: object) -> Change:
    return lambda board: closeout._card(board, card_id).update(fields)


def _edit(card_id: str, scenario_id: str, **fields: object) -> Change:
    return lambda board: _bdd(board, card_id, scenario_id).update(fields)


def _add(card: dict) -> Change:
    return lambda board: board["items"].append(card)


def _add_scenario(card_id: str, scenario: dict) -> Change:
    return lambda board: closeout._card(board, card_id)["bdd"].append(scenario)


def _drop(card_id: str) -> Change:
    return lambda board: board["items"].remove(closeout._card(board, card_id))


def _write(repo: Path, text: str) -> None:
    (repo / BOARD).write_text(text, encoding="utf-8")


def _guard(repo: Path, change: Change | None = None, *, labels: str = "", title: str = TITLE,
           ref: str = "fix/work", base: dict | None = None, prepare: Change = _in_review, **kw: object) -> str:
    """Commit the base board, then a PR that also changes code; what the guard says, exit code first."""
    before = base or _base()
    closeout._rebase_fixture(repo, before)
    board = json.loads(json.dumps(before))
    prepare(board)
    if change:
        change(board)
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    closeout._head(repo, board)
    return _said(repo, labels=labels, title=title, ref=ref, **kw)


def _said(repo: Path, **kw: object) -> str:
    p = closeout._run_guard(repo, **kw)
    return f"{p.returncode}\n{closeout._out(p)}"


def _passes(said: str) -> None:
    assert said.startswith("0\n"), said


def _refuses(said: str, *messages: str) -> None:
    assert said.startswith("1\n"), said
    for message in messages:
        assert message in said, said


# --- the card of the Task -------------------------------------------------------------------------

def test_should_pass_when_a_task_updates_its_own_card_and_scenarios(repo: Path) -> None:
    def change(board: dict) -> None:
        board["updatedAt"] = T2
        for story in (PARENT, FAR):
            _note(board, story)
        _bdd(board, PARENT, "A-1")["tests"] = ["first"]
        # Between the old ones: the order of the tests says nothing.
        _bdd(board, PARENT, "A-2")["tests"] = ["one", "new", "two"]

    _passes(_guard(repo, change))


@pytest.mark.parametrize("field,value", [
    ("title", "renamed"), ("estimate", {"hours": 9}), ("scenarioIds", ["A-1"]), ("parentId", EPIC),
    ("approvedBy", "Owner"), ("completedAt", T2), ("bdd", []), ("owner", "someone"), ("remark", "x"),
])
def test_should_fail_when_a_task_changes_another_field_of_its_card(repo: Path, field: str, value: object) -> None:
    _refuses(_guard(repo, _set(TASK, **{field: value})), f"{TASK}.{field}: Task PR 不可修改這個欄位")


@pytest.mark.parametrize("field", ["notes", "history"])
@pytest.mark.parametrize("how", ["rewritten", "removed", "inserted", "no list", "one character"])
def test_should_fail_when_old_records_change(repo: Path, field: str, how: str) -> None:
    def change(board: dict) -> None:
        card = closeout._card(board, TASK)
        text = "text" if field == "notes" else "by"
        if how == "rewritten":
            card[field][0][text] = "other"
        elif how == "one character":
            card[field][0][text] += "\u00ad"
        elif how == "removed":
            del card[field][0]
        elif how == "inserted":
            card[field].insert(0, card[field][-1])
        else:
            del card[field]

    _refuses(_guard(repo, change), f"{TASK}.{field}: 只能接在最後面")


def _reversed(value: object) -> object:
    if isinstance(value, dict):
        return {name: _reversed(value[name]) for name in reversed(value)}
    return [_reversed(x) for x in value] if isinstance(value, list) else value


def test_should_not_count_the_order_of_fields_as_a_change(repo: Path) -> None:
    def change(board: dict) -> None:
        board["items"] = [_reversed(card) for card in board["items"]]

    _passes(_guard(repo, change))


def test_should_still_count_the_order_of_a_list(repo: Path) -> None:
    def change(board: dict) -> None:
        closeout._card(board, TASK)["history"][:2] = reversed(closeout._card(board, TASK)["history"][:2])

    _refuses(_guard(repo, change), f"{TASK}.history: 只能接在最後面")


def test_should_fail_when_the_task_was_done(repo: Path) -> None:
    base = closeout._close(_in_review(_base()), TASK)
    _refuses(_guard(repo, base=base), f"{TASK}: base 的狀態是 Done，不可再修改")


def _new_task(**fields: object) -> dict:
    card = closeout._task(NEW)
    card.update(parentId=PARENT, scenarioIds=["A-3"], **fields)
    return card


def _untouched(board: dict) -> dict:
    return board


def test_should_pass_when_a_task_brings_its_own_card(repo: Path) -> None:
    def change(board: dict) -> None:
        board["items"].insert(3, _new_task())
        _bdd(board, PARENT, "A-3")["status"] = "Red"

    _passes(_guard(repo, change, title=f"fix: new [{NEW}]", prepare=_untouched))


@pytest.mark.parametrize("fields,message", [
    ({"approvedBy": "Owner"}, "新增的 Task 不可有欄位 approvedBy"),
    ({"completedAt": T2}, "新增的 Task 不可有欄位 completedAt"),
    ({"bdd": [_scenario("N-1", "Green")]}, "新增的 Task 不可有欄位 bdd"),
    ({"parentId": None}, "parentId 必須是 base 看板已有的卡片"),
])
def test_should_fail_when_a_new_card_says_too_much(repo: Path, fields: dict, message: str) -> None:
    def change(board: dict) -> None:
        card = _new_task()
        card.update(fields)
        board["items"].append(card)
        _bdd(board, PARENT, "A-3")["status"] = "Red"

    _refuses(_guard(repo, change, title=f"fix: new [{NEW}]", prepare=_untouched), f"{NEW}: ", message)


def test_should_fail_when_the_parent_of_a_new_card_is_new_too(repo: Path) -> None:
    def change(board: dict) -> None:
        board["items"] += [_story("PD-S-90", _scenario("N-1")), _new_task()]
        closeout._card(board, NEW)["parentId"] = "PD-S-90"
        _bdd(board, PARENT, "A-3")["status"] = "Red"

    _refuses(_guard(repo, change, title=f"fix: new [{NEW}]", labels=SPEC, prepare=_untouched),
             f"{NEW}: 新增的 Task 的 parentId 必須是 base 看板已有的卡片")


@pytest.mark.parametrize("change", [
    _edit(PARENT, "A-3", status="Red"),
    _edit(PARENT, "A-1", tests=["x"]),
    _edit(PARENT, "A-1", status="Red"),
])
def test_should_fail_when_a_new_card_lists_a_scenario_of_another_task(repo: Path, change: Change) -> None:
    def add(board: dict) -> None:
        _add(_new_task())(board)
        _set(NEW, scenarioIds=["A-3", "A-1"])(board)
        _edit(PARENT, "A-3", status="Red")(board)
        _edit(PARENT, "A-1", status="Red")(board)
        change(board)

    said = _guard(repo, add, title=f"fix: new [{NEW}]", prepare=_untouched)
    _refuses(said, f"{NEW}.scenarioIds: A-1 已屬於 {TASK}，新增的 Task 要列出它需要 spec-change 標籤",
             f"{PARENT} 的 bdd[A-1].")
    assert "A-3" not in said
    _passes(_said(repo, labels=SPEC, title=f"fix: new [{NEW}]", ref="fix/work"))


def test_should_pass_when_two_tasks_shared_a_scenario_before(repo: Path) -> None:
    base = _base()
    _set(OTHER, scenarioIds=["A-1", "A-2"])(base)
    _passes(_guard(repo, _edit(PARENT, "A-2", tests=["one", "two", "x"]), base=base))


# --- scenarios and Stories ------------------------------------------------------------------------

@pytest.mark.parametrize("change,message", [
    (_edit(PARENT, "A-3", status="Red"), f"{PARENT} 的 bdd[A-3].status: 不可由 None 改成 Red（不在對應 Task 的 scenarioIds）"),
    (_edit(PARENT, "A-3", tests=["x"]), f"{PARENT} 的 bdd[A-3].tests: 一般 Task PR 不可修改（不在對應 Task 的 scenarioIds）"),
    (_edit(FAR, "B-2", status="Red"), f"{FAR} 的 bdd[B-2].status: "),
    (_edit(ALIEN, "C-1", tests=["old", "x"]), f"{ALIEN} 的 bdd[C-1].tests: "),
    (_edit(PARENT, "A-1", status="Green"), f"{PARENT} 的 bdd[A-1].status: 不可由 None 改成 Green"),
    (_edit(PARENT, "A-2", status="Green"), f"{PARENT} 的 bdd[A-2].status: 不可由 Red 改成 Green"),
    (_edit(PARENT, "A-2", status="None"), f"{PARENT} 的 bdd[A-2].status: 不可由 Red 改成 None"),
    (_edit(PARENT, "A-2", tests=["one", "x"]), f"{PARENT} 的 bdd[A-2].tests: 只能增加"),
    (_edit(PARENT, "A-1", title="other"), f"{PARENT} 的 bdd[A-1].title: 修改情境內容需要 spec-change 標籤"),
    (_edit(PARENT, "A-1", then="other"), f"{PARENT} 的 bdd[A-1].then: 修改情境內容需要 spec-change 標籤"),
    (_add_scenario(PARENT, _scenario("A-9")), f"{PARENT} 的 bdd[A-9]: 新增情境需要 spec-change 標籤"),
    (_add_scenario(PARENT, _scenario("A-3")), f"{PARENT} 的 bdd[A-3].id: ID 重複（不分大小寫）"),
    (lambda board: closeout._card(board, PARENT)["bdd"].pop(), f"{PARENT} 的 bdd[A-3]: 不可刪除情境"),
])
def test_should_fail_when_a_scenario_changes_otherwise(repo: Path, change: Change, message: str) -> None:
    _refuses(_guard(repo, change), message)


@pytest.mark.parametrize("field,value", [
    ("status", "In Progress"), ("light", "Green"), ("tdd", "Green"), ("title", "x"), ("approvedBy", "Owner"),
    ("history", []), ("estimate", {"storyPoints": 9}),
])
def test_should_fail_when_a_task_changes_another_field_of_its_story(repo: Path, field: str, value: object) -> None:
    _refuses(_guard(repo, _set(PARENT, **{field: value})), f"{PARENT}.{field}: 不是對應的 Task")


def test_should_fail_when_old_notes_of_the_story_change(repo: Path) -> None:
    def change(board: dict) -> None:
        notes = closeout._card(board, PARENT)["notes"]
        notes.insert(0, {"at": T2, "by": "dev-agent", "text": "in between"})

    _refuses(_guard(repo, change), f"{PARENT}.notes: 只能接在最後面")


# --- everything else ------------------------------------------------------------------------------

@pytest.mark.parametrize("card_id", [OTHER, TODO, CLOSED, ALIEN, EPIC, RELEASE])
def test_should_fail_when_a_task_touches_another_card(repo: Path, card_id: str) -> None:
    _refuses(_guard(repo, _set(card_id, updatedAt=T3, remark="x")), f"{card_id}.updatedAt: ", f"{card_id}.remark: ")


def test_should_fail_when_a_task_adds_notes_to_another_card(repo: Path) -> None:
    _refuses(_guard(repo, lambda board: _note(board, OTHER)), f"{OTHER}.notes: 不是對應的 Task")


def test_should_fail_when_a_task_adds_or_removes_another_card(repo: Path) -> None:
    def change(board: dict) -> None:
        _drop(TODO)(board)
        _add(_todo(NEW))(board)

    _refuses(_guard(repo, change), f"{TODO}: Task PR 不可刪除卡片", f"{NEW}: 一般 Task PR 不可新增自己以外的卡片")


@pytest.mark.parametrize("change,field", [
    (lambda board: board.update(project="x"), "project"),
    (lambda board: board.pop("migration"), "migration"),
])
def test_should_fail_when_a_top_level_field_changes(repo: Path, change: Change, field: str) -> None:
    _refuses(_guard(repo, change), f"Task PR 不可修改看板最上層欄位：{field}")


def test_should_fail_when_a_top_level_field_is_new(repo: Path) -> None:
    _refuses(_guard(repo, lambda board: board.update(extra=None)), "看板: 沒有這個欄位：extra")


@pytest.mark.parametrize("gone", [True, False])
def test_should_tell_a_missing_field_from_an_empty_one(repo: Path, gone: bool) -> None:
    base = _base()
    epic = closeout._card(base, EPIC)
    epic.pop("parentId", None)
    if gone:
        epic["parentId"] = None
    change = (lambda board: closeout._card(board, EPIC).pop("parentId")) if gone else _set(EPIC, parentId=None)
    _refuses(_guard(repo, change, base=base), f"{EPIC}.parentId: 不是對應的 Task")


def test_should_count_the_order_of_a_list_as_a_change(repo: Path) -> None:
    base = _base()
    closeout._card(base, OTHER)["acceptance"] = ["first", "second"]
    _refuses(_guard(repo, _set(OTHER, acceptance=["second", "first"]), base=base), f"{OTHER}.acceptance: 不是對應的 Task")


def test_should_pass_when_only_the_layout_of_the_board_changes(repo: Path) -> None:
    board = _in_review(_base())
    closeout._rebase_fixture(repo, board)
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    _write(repo, json.dumps(board, ensure_ascii=True))
    closeout._commit(repo, "head")
    _passes(_said(repo, title=TITLE, labels="", ref="fix/work"))


# --- spec-change ----------------------------------------------------------------------------------

def test_should_pass_when_a_specification_pr_plans_work(repo: Path) -> None:
    def change(board: dict) -> None:
        waiting = {**_todo("PD-T-91"), "light": "Red", "lightReason": "待決策：which one"}
        board["items"] += [_todo(NEW), waiting, _story("PD-S-90", _scenario("N-1"))]
        _add_scenario(PARENT, _scenario("A-9"))(board)
        _edit(ALIEN, "C-1", then="clearer", tests=["renamed"])(board)
        _set(TODO, title="clearer", estimate={"hours": 3}, scenarioIds=["A-9"], parentId=FAR)(board)
        _set(OTHER, estimate={"hours": 3})(board)
        _set(ALIEN, title="clearer")(board)
        for card_id in (TODO, OTHER, CLOSED, ALIEN):
            _note(board, card_id)

    _passes(_guard(repo, change, labels=f"{SPEC}, docs"))


@pytest.mark.parametrize("change,message", [
    (_edit(PARENT, "A-3", status="Red"), f"{PARENT} 的 bdd[A-3].status: "),
    (_edit(PARENT, "A-2", status="Green"), f"{PARENT} 的 bdd[A-2].status: "),
    (_add_scenario(PARENT, _scenario("A-9", "Red")), f"{PARENT} 的 bdd[A-9]: 新情境的 status 必須是 None"),
    (lambda board: closeout._card(board, PARENT)["bdd"].pop(), f"{PARENT} 的 bdd[A-3]: 不可刪除情境"),
    (_set(OTHER, scenarioIds=["A-1"]), f"{OTHER}.scenarioIds: "),
    (_set(OTHER, status="Done", light="Blue"), f"{OTHER}.status: "),
    (_set(TODO, prUrl="https://github.com/example/repo/pull/9"), f"{TODO}.prUrl: "),
    (_set(CLOSED, title="x"), f"{CLOSED}.title: "),
    (_set(RELEASE, title="x"), f"{RELEASE}.title: "),
    (_drop(TODO), f"{TODO}: Task PR 不可刪除卡片"),
    (_add(closeout._task(NEW)), f"{NEW}: 新卡的 status 必須是 Backlog 或 Todo"),
    (_add({**_todo(NEW), "light": "Green"}), f"{NEW}: 新卡的 light 必須是 Gray"),
    (_add({**_todo(NEW), "light": "Red", "lightReason": "x"}), f"{NEW}: 新卡的 light 必須是 Gray"),
    (_add({**_todo(NEW), "tdd": "Green"}), f"{NEW}: 新卡的 tdd 必須是 None"),
    (_add({**_todo(NEW), "ci": "Green"}), f"{NEW}: 新卡的 ci 必須是 None"),
    (_add({**_todo(NEW), "approvedBy": "Owner"}), f"{NEW}: 新卡不可有欄位 approvedBy"),
    (_add({**_todo(NEW), "startedAt": T1}), f"{NEW}: 新卡不可有欄位 startedAt"),
    (_add({**_release(), "id": "PD-D-02", "version": "v1.1.0-rc.1"}), "PD-D-02: 不可新增 Deployment 卡"),
    (_add(_story("PD-S-90", _scenario("N-1", "Green"))), "PD-S-90 的 bdd[N-1]: 新情境的 status 必須是 None"),
])
def test_should_fail_when_a_specification_pr_claims_progress(repo: Path, change: Change, message: str) -> None:
    _refuses(_guard(repo, change, labels=SPEC), message)


# --- story-evidence -------------------------------------------------------------------------------

def _accepted(board: dict) -> None:
    for card_id, scenario_id, tests in ((PARENT, "A-2", ["one", "two", "x"]), (ALIEN, "C-1", ["old", "x"])):
        _edit(card_id, scenario_id, status="Green", tests=tests)(board)
        _note(board, card_id)


def test_should_pass_when_evidence_turns_scenarios_green(repo: Path) -> None:
    _passes(_guard(repo, _accepted, labels=EVIDENCE))


def test_should_fail_when_scenarios_turn_green_without_the_label(repo: Path) -> None:
    _refuses(_guard(repo, _accepted, labels="docs"), f"{PARENT} 的 bdd[A-2].status: ", f"{ALIEN} 的 bdd[C-1].status: ",
             f"{ALIEN}.notes: ", "轉 Green 需要 story-evidence 標籤")


@pytest.mark.parametrize("change,message", [
    (_edit(ALIEN, "C-1", tests=["x"]), f"{ALIEN} 的 bdd[C-1].tests: 只能增加"),
    (_edit(ALIEN, "C-1", status="None"), f"{ALIEN} 的 bdd[C-1].status: "),
    (_edit(FAR, "B-2", status="Red"), f"{FAR} 的 bdd[B-2].status: "),
    (_edit(ALIEN, "C-1", then="x"), f"{ALIEN} 的 bdd[C-1].then: "),
    (_add_scenario(ALIEN, _scenario("C-9", "Green")), f"{ALIEN} 的 bdd[C-9]: 新增情境需要 spec-change 標籤"),
    (_set(ALIEN, status="In Review"), f"{ALIEN}.status: "),
    (lambda board: _note(board, OTHER), f"{OTHER}.notes: "),
    (_set(EPIC, updatedAt=T2), f"{EPIC}.updatedAt: "),
])
def test_should_fail_when_evidence_changes_something_else(repo: Path, change: Change, message: str) -> None:
    _refuses(_guard(repo, change, labels=EVIDENCE), message)


# --- one Task for one PR --------------------------------------------------------------------------

def test_should_fail_when_the_title_names_two_tasks(repo: Path) -> None:
    _refuses(_guard(repo, title=f"feat: work [{TASK}] [{OTHER}]"), f"PR 的標題和分支只能寫同一張 Task，現在寫了：{TASK}, {OTHER}")


def test_should_fail_when_branch_and_title_name_different_tasks(repo: Path) -> None:
    _refuses(_guard(repo, ref=f"feature/{OTHER}-work"), f"PR 的標題和分支只能寫同一張 Task，現在寫了：{TASK}, {OTHER}")


@pytest.mark.parametrize("branch", ["feature/{}", "fix/{}-work", "chore/{}", "{}", "{}-work", "dev/me/{}/work", "fix/again-{}"])
@pytest.mark.parametrize("lower", [False, True])
def test_should_fail_when_any_branch_names_another_task(repo: Path, branch: str, lower: bool) -> None:
    said = _guard(repo, ref=branch.format(OTHER.lower() if lower else OTHER))
    _refuses(said, f"PR 的標題和分支只能寫同一張 Task，現在寫了：{TASK}, {OTHER}")


@pytest.mark.parametrize("branch", ["feature/{}", "fix/{}-work", "fix/{}", "fix/PD-T-99-work", "fix/{}1", f"fix/{OTHER}1-work", f"fix/x{OTHER}", "work"])
def test_should_pass_when_the_branch_names_the_same_task_or_none(repo: Path, branch: str) -> None:
    _passes(_guard(repo, ref=branch.format(TASK)))


@pytest.mark.parametrize("ref", ["fix/{}-work", "feature/{}"])
def test_should_not_take_the_task_from_other_branches(repo: Path, ref: str) -> None:
    _refuses(_guard(repo, title="fix: work", ref=ref.format(TASK)), "PR 沒有對應的 Task 卡片")


@pytest.mark.parametrize("title", [TITLE, "feat: work"])
def test_should_take_the_longest_id_when_one_is_the_start_of_another(repo: Path, title: str) -> None:
    base = _base()
    base["items"].insert(0, _todo("PD-T"))
    said = _guard(repo, base=base, title=title, ref=f"feature/{TASK}-work")
    _passes(said)
    assert f"對應卡片：{TASK}" in said


def test_should_keep_to_the_task_of_the_branch_when_the_title_names_none(repo: Path) -> None:
    said = _guard(repo, lambda board: _note(board, OTHER), title="feat: work", ref=f"feature/{TASK}-work")
    _refuses(said, f"{OTHER}.notes: ")


# --- release and hotfix branches ------------------------------------------------------------------

@pytest.mark.parametrize("branch", ["release/v1", "hotfix/v1"])
def test_should_pass_when_a_release_changes_its_deployment(repo: Path, branch: str) -> None:
    def change(board: dict) -> None:
        _set(RELEASE, status="Deploying", light="Green", updatedAt=T2, history=[{"at": T2, "to": "Deploying"}])(board)
        _add({**_release(), "id": "PD-D-02", "version": "v1.1.0-rc.1"})(board)
        board["updatedAt"] = T2
        (repo / "CHANGELOG.md").write_text("v1\n", encoding="utf-8")

    _passes(_guard(repo, change, title="chore: release", ref=branch, prepare=_untouched))


@pytest.mark.parametrize("branch", ["release/v1", "hotfix/v1"])
@pytest.mark.parametrize("change,message", [
    (_set(OTHER, status="Done", light="Blue"), f"{OTHER}: 發版 PR 只可新增或修改 Deployment 卡（改了：status, light）"),
    (_set(RELEASE, level="Task", status="Todo"), f"{RELEASE}: 發版 PR 只可新增或修改 Deployment 卡"),
    (_set(OTHER, level="Deployment", status="Planned"), f"{OTHER}: 發版 PR 只可新增或修改 Deployment 卡"),
    (_add(_todo(NEW)), f"{NEW}: 發版 PR 只可新增或修改 Deployment 卡"),
    (_drop(TODO), f"{TODO}: 發版 PR 不可刪除卡片"),
    (_set(RELEASE, notes=[]), f"{RELEASE}.notes: 只能接在最後面"),
    (lambda board: board.update(project="x"), "發版 PR 不可修改看板最上層欄位：project"),
])
def test_should_fail_when_a_release_changes_something_else(repo: Path, branch: str, change: Change, message: str) -> None:
    _refuses(_guard(repo, change, title=TITLE, ref=branch, prepare=_untouched), message)


@pytest.mark.parametrize("branch", ["release/v1", "hotfix/v1"])
def test_should_apply_only_the_closeout_rules_when_a_release_branch_has_that_label(repo: Path, branch: str) -> None:
    said = _guard(repo, lambda board: closeout._close(board, OTHER), ref=branch, prepare=_untouched, labels="board-closeout")
    _refuses(said, "board-closeout PR 只能修改 docs/board.json")
    assert "發版 PR 只可" not in said
    board = closeout._close(_base(), OTHER)
    closeout._rebase_fixture(repo, _base())
    closeout._head(repo, board)
    said = _said(repo, labels="board-closeout", title="chore: close", ref=branch)
    # A release must always say what is new; that is the only thing missing.
    _refuses(said, "必須更新 CHANGELOG.md", "AI Dev Guard 未通過：1 項")


# --- what is compared -----------------------------------------------------------------------------

def _merge_with_moved_main(repo: Path, change: Change | None = None) -> str:
    """HEAD is what CI checks out: the PR merged into a main that has moved on. Returns the old main."""
    closeout._rebase_fixture(repo, _base())
    old = closeout._git(repo, "rev-parse", "HEAD")
    closeout._git(repo, "checkout", "-q", "-b", "pr")
    board = _in_review(_base())
    if change:
        change(board)
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    closeout._head(repo, board)
    closeout._git(repo, "checkout", "-q", "main")
    moved = _base()
    closeout._close(moved, OTHER)
    closeout._head(repo, moved)
    closeout._git(repo, "update-ref", "refs/remotes/origin/main", "HEAD")
    closeout._git(repo, *closeout.GIT_ID, "merge", "-q", "--no-ff", "--no-commit", "-s", "ours", "pr")
    closeout._close(board, OTHER)
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    closeout._head(repo, board)
    return old


def test_should_not_count_what_main_changed_meanwhile(repo: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("GITHUB_BASE_REF", "main")
    old = _merge_with_moved_main(repo)
    _passes(_said(repo, title=TITLE, labels="", ref="fix/work", base_sha=old))


def test_should_still_find_what_the_pr_changed_when_main_moved(repo: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("GITHUB_BASE_REF", "main")
    old = _merge_with_moved_main(repo, _set(TODO, title="x"))
    said = _said(repo, title=TITLE, labels="", ref="fix/work", base_sha=old)
    _refuses(said, f"{TODO}.title: ")
    assert OTHER not in said


def test_should_not_take_a_merge_of_the_pr_itself_for_main(repo: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """The first parent counts only when it is on the target branch."""
    monkeypatch.setenv("GITHUB_BASE_REF", "main")
    closeout._rebase_fixture(repo, _base())
    base = closeout._git(repo, "rev-parse", "HEAD")
    closeout._git(repo, "update-ref", "refs/remotes/origin/main", "HEAD")
    closeout._git(repo, "branch", "side")
    board = _in_review(_base())
    _set(TODO, title="x")(board)
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    closeout._head(repo, board)
    closeout._git(repo, "checkout", "-q", "side")
    closeout._commit(repo, "side")
    closeout._git(repo, "checkout", "-q", "main")
    closeout._git(repo, *closeout.GIT_ID, "merge", "-q", "--no-ff", "-m", "merge", "side")
    _refuses(_said(repo, title=TITLE, labels="", ref="fix/work", base_sha=base), f"{TODO}.title: ")


@pytest.mark.parametrize("ref,what", [("fix/work", "Task PR"), ("release/v1", "發版 PR")])
@pytest.mark.parametrize("base_board", ["", "{ broken", '{"version": 1}'])
def test_should_fail_when_the_base_board_cannot_be_read(repo: Path, ref: str, what: str, base_board: str) -> None:
    if base_board:
        _write(repo, base_board)
    else:
        (repo / BOARD).unlink()
    closeout._commit(repo, "base2")
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    closeout._head(repo, _in_review(_base()))
    _refuses(_said(repo, title=TITLE, labels="", ref=ref), f"{what} ", "base")


@pytest.mark.parametrize("ref,message", [
    ("fix/work", "需要 BASE_SHA 才能比對 base 的看板"), ("release/v1", "發版 PR 需要可用的 BASE_SHA"),
])
def test_should_fail_when_the_base_is_missing(repo: Path, ref: str, message: str) -> None:
    _refuses(_guard(repo, ref=ref, prepare=_in_review, base_sha=""), message)


def test_should_fail_when_the_base_is_not_part_of_the_pr(repo: Path) -> None:
    closeout._git(repo, "checkout", "-q", "-b", "elsewhere")
    closeout._commit(repo, "elsewhere")
    other = closeout._git(repo, "rev-parse", "HEAD")
    closeout._git(repo, "checkout", "-q", "main")
    _refuses(_guard(repo, base_sha=other), "Task PR 需要可用的 BASE_SHA")


def test_should_fail_when_the_board_of_the_pr_cannot_be_read(repo: Path) -> None:
    closeout._rebase_fixture(repo, _base())
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    _write(repo, "{ broken")
    closeout._commit(repo, "head")
    _refuses(_said(repo, title=TITLE, labels="", ref="fix/work"), "docs/board.json 無法解析")


# --- the file itself, in every kind of PR --------------------------------------------------------

MODES = {
    "task": {"title": TITLE, "labels": "", "ref": "fix/work"},
    "board only": {"title": TITLE, "labels": "", "ref": "fix/work"},
    "closeout": {"title": "chore: close", "labels": "board-closeout", "ref": "chore/close"},
    "story": {"title": f"chore: accept {PARENT}", "labels": "", "ref": "chore/accept"},
    "release": {"title": "chore: release", "labels": "", "ref": "release/v1"},
}


def _with_file(repo: Path, mode: str, content: bytes) -> str:
    """The PR of this kind, with this as its board."""
    closeout._rebase_fixture(repo, _base())
    if mode == "task":
        (repo / "README.md").write_text("changed\n", encoding="utf-8")
    (repo / BOARD).write_bytes(content)
    closeout._commit(repo, "head")
    return _said(repo, **MODES[mode])


@pytest.mark.parametrize("mode", MODES)
@pytest.mark.parametrize("content", ["null", "[]", "0", '""', "false", "[1]", '"x"', "true"])
def test_should_fail_when_the_board_is_not_an_object(repo: Path, mode: str, content: str) -> None:
    _refuses(_with_file(repo, mode, content.encode()), "docs/board.json 無法解析：最外層必須是物件")


@pytest.mark.parametrize("mode", MODES)
@pytest.mark.parametrize("content,message", [("{}", "看板: 缺少欄位 items"), ('{"version": 1, "items": {}}', "看板.items: 必須是清單")])
def test_should_fail_when_the_top_level_is_incomplete(repo: Path, mode: str, content: str, message: str) -> None:
    _refuses(_with_file(repo, mode, content.encode()), message)


@pytest.mark.parametrize("mode", MODES)
@pytest.mark.parametrize("encoding", ["utf-8-sig", "utf-16", "utf-16-be", "latin-1"])
def test_should_fail_when_the_board_is_not_plain_utf8(repo: Path, mode: str, encoding: str) -> None:
    board = _in_review(_base())
    board["project"] = "caf\u00e9"
    text = json.dumps(board, ensure_ascii=False)
    content = text.encode(encoding)
    if encoding == "utf-16-be":
        content = b"\xfe\xff" + content
    _refuses(_with_file(repo, mode, content), "docs/board.json 無法解析：必須是 UTF-8，而且沒有 BOM")


@pytest.mark.parametrize("mode", MODES)
@pytest.mark.parametrize("field", ["level", "status", "light", "tdd", "ci"])
def test_should_fail_when_a_value_is_not_exactly_one_of_the_options(repo: Path, mode: str, field: str) -> None:
    board = _in_review(_base())
    closeout._card(board, TASK)[field] += "\u00ad"
    _refuses(_with_file(repo, mode, json.dumps(board).encode()), f"{TASK}.{field}: 必須完全等於 ")


@pytest.mark.parametrize("field,value", [
    ("releaseType", "RC"), ("environment", "Staging"), ("strategy", "Canary"), ("healthChecks", "Green"),
])
def test_should_compare_the_options_of_a_deployment_exactly(repo: Path, field: str, value: str) -> None:
    board = _base()
    _set(RELEASE, **{field: value + "\u00ad"})(board)
    _refuses(_with_file(repo, "release", json.dumps(board).encode()), f"{RELEASE}.{field}: 必須完全等於 ")


def test_should_compare_the_status_of_a_scenario_exactly(repo: Path) -> None:
    board = _in_review(_base())
    _edit(ALIEN, "C-1", status="Red\u00ad")(board)
    _refuses(_with_file(repo, "task", json.dumps(board).encode()), f"{ALIEN} 的 bdd[C-1].status: 必須完全等於 None/Red/Green")


@pytest.mark.parametrize("card_id,change", [
    (ALIEN, _edit(ALIEN, "C-1", id="C-1\n")), (PARENT, _edit(PARENT, "A-3", id="A-3\u00ad")), (OTHER, _set(OTHER, id=OTHER + "\n")),
])
def test_should_fail_when_an_id_has_other_characters(repo: Path, card_id: str, change: Change) -> None:
    board = _in_review(_base())
    change(board)
    _refuses(_with_file(repo, "task", json.dumps(board).encode()), card_id, "id 格式錯誤")


@pytest.mark.parametrize("mode", MODES)
@pytest.mark.parametrize("where", ["board", "card", "scenario", "note"])
def test_should_fail_when_a_field_name_has_other_characters(repo: Path, mode: str, where: str) -> None:
    board = _in_review(_base())
    target = {"board": board, "card": closeout._card(board, TASK), "scenario": _bdd(board, PARENT, "A-1"),
              "note": closeout._card(board, TASK)["notes"][0]}[where]
    target["status\u00ad"] = "x"
    _refuses(_with_file(repo, mode, json.dumps(board).encode()), "沒有這個欄位：status\u00ad")


def test_should_say_the_same_in_a_process_with_another_encoding(repo: Path) -> None:
    def change(board: dict) -> None:
        _bdd(board, PARENT, "A-1")["tests"] = ["測試"]

    base = _base()
    for card in base["items"]:
        card["title"] += " 看板 caf\u00e9"
    latin = "[Console]::OutputEncoding = [Text.Encoding]::Latin1; $OutputEncoding = [Text.Encoding]::ASCII"
    _passes(_guard(repo, change, base=base, own_process=latin))
    _edit_board(repo, _set(TODO, title="x"))
    said = _said(repo, title=TITLE, labels="", ref="fix/work", base_sha=closeout._git(repo, "rev-parse", "HEAD~2"), own_process=latin)
    _refuses(said, f"{TODO}.title: 不是對應的 Task")
    assert said.splitlines() == _said(
        repo, title=TITLE, labels="", ref="fix/work", base_sha=closeout._git(repo, "rev-parse", "HEAD~2")).splitlines()


def _edit_board(repo: Path, change: Change) -> None:
    board = json.loads((repo / BOARD).read_text(encoding="utf-8"))
    change(board)
    closeout._head(repo, board)


@pytest.mark.parametrize("mode", MODES)
@pytest.mark.parametrize("old,new,message", [
    ('"remark": "r"', '"remark": "r", "Status": "In Review"', f"{OTHER}: 欄位名稱重複：Status"),
    ('"remark": "r"', '"remark": "r", "remark": "r"', f"{OTHER}: 欄位名稱重複：remark"),
    ('"remark": "r"', '"Remark": "r"', f"{OTHER}: 欄位名稱 Remark 要寫成 remark"),
])
def test_should_fail_when_field_names_are_not_as_in_the_schema(
    repo: Path, mode: str, old: str, new: str, message: str,
) -> None:
    board = _in_review(_base())
    closeout._card(board, OTHER)["remark"] = "r"
    text = json.dumps(board, ensure_ascii=False)
    assert text.count(old) == 1
    _write(repo, text.replace(old, new))
    closeout._commit(repo, "head")
    _refuses(_said(repo, **MODES[mode]), message)


@pytest.mark.parametrize("old,new,message", [
    ('"project": ', '"Project": ', "看板: 欄位名稱 Project 要寫成 project"),
    ('"id": "C-1", ', '"id": "C-1", "Status": "Green", ', f"{ALIEN} 的 bdd[C-1]: 欄位名稱重複：status"),
    ('"text": "only here"', '"Text": "only here"', f"{OTHER}.notes: 欄位名稱 Text 要寫成 text"),
    ('"hours": 7', '"Hours": 7', f"{OTHER}.estimate: 欄位名稱 Hours 要寫成 hours"),
    ('"Any": 1', '"Any": 1, "any": 2', f"{OTHER}.legacyTask: 欄位名稱重複：any"),
])
def test_should_check_field_names_everywhere(repo: Path, old: str, new: str, message: str) -> None:
    board = _in_review(_base())
    card = closeout._card(board, OTHER)
    card.update(legacyTask={"Any": 1, "Status": "kept as it was"}, estimate={"hours": 7})
    card["notes"][0]["text"] = "only here"
    text = json.dumps(board, ensure_ascii=False)
    assert text.count(old) == 1
    closeout._rebase_fixture(repo, board)
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    closeout._commit(repo, "head")
    _passes(_said(repo, **MODES["task"]))
    _write(repo, text.replace(old, new))
    closeout._commit(repo, "head2")
    _refuses(_said(repo, **MODES["task"]), message)
