"""PD-GUARD-BOARD-SCOPE-01: the whole board is checked against one table before anything else decides.

The table in ``board-scope.ps1`` says what is allowed; everything else is refused. These
tests have their own copy of the table and generate the boards from it: every field
with values of every other kind, in every kind of PR and with every set of labels.
"""

from __future__ import annotations

import json
import os
import random
import re
import subprocess
from collections.abc import Callable
from pathlib import Path

import pytest

import test_ai_dev_guard_board_scope as scope
import test_ai_dev_guard_closeout as closeout
from test_ai_dev_guard_board_scope import ALIEN, FAR, NEW, PARENT, RELEASE, TITLE
from test_ai_dev_guard_closeout import BOARD, GUARD_DIR, OTHER, PWSH, ROOT, T1, T2, TASK, repo  # noqa: F401

STOPPED = "看板格式不符，其他檢查沒有執行"

LEVEL = ["Epic", "Feature", "Story", "Task", "Deployment"]
STATUS = ["Backlog", "Todo", "In Progress", "In Review", "Done"]
RELEASE_STATUS = ["Planned", "Deploying", "Verifying", "Released", "Rolled Back"]
TDD = ["None", "Red", "Green"]
# Options are lists, other kinds are names. "card" and "scenario": an ID that exists; "[x]": a list of x.
TABLE: dict[str, dict[str, object]] = {
    "board": {"version": "number", "project": "text", "updatedAt": "text", "items": "[item]", "migration": "free"},
    "item": {
        "id": "id", "level": LEVEL, "title": "text", "parentId": "card?", "status": STATUS,
        "light": ["Gray", "Green", "Yellow", "Red", "Blue"], "lightReason": "text", "createdAt": "text",
        "updatedAt": "text", "startedAt": "text", "completedAt": "text", "approvedBy": "text", "owner": "text",
        "role": "text", "sprint": "text", "tdd": TDD, "ci": ["None", "Pending", "Green", "Red"], "prUrl": "text",
        "estimate": "estimate", "hours": "number", "scenarioIds": "[scenario]", "bdd": "[bdd]", "notes": "[notes]",
        "history": "[history]", "remark": "text", "acceptance": "[text]", "legacyTask": "free", "version": "text",
        "releaseType": ["Major", "Minor", "Patch", "Hotfix", "RC"], "environment": ["Dev", "Staging", "Prod"],
        "strategy": ["Direct", "Canary", "Gradual", "FeatureFlag"], "rolloutPercent": "number",
        "healthChecks": ["None", "Pending", "Green", "Yellow", "Red"], "rollbackPlan": "text", "rollbackRef": "text",
        "gitRef": "text", "commitSha": "text", "changelogUrl": "text", "buildUrl": "text", "featureFlags": "[text]",
        "includes": "[card]", "deployedAt": "text",
    },
    "estimate": {"storyPoints": "number", "hours": "number"},
    "bdd": {"id": "id", "title": "text", "given": "text", "when": "text", "then": "text", "test": "text",
            "tests": "[text]", "status": TDD},
    "notes": {"at": "text", "by": "text", "text": "text"},
    "history": {"at": "text", "from": "text", "to": "text", "by": "text", "note": "text", "text": "text"},
}
REQUIRED = {"board": {"version", "project", "updatedAt", "items"}, "bdd": {"id", "title", "status"},
            "item": {"id", "level", "title", "status", "light"}, "notes": {"text"}, "history": {"at"}, "estimate": set()}


def _copy(board: dict) -> dict:
    return json.loads(json.dumps(board))


def _full_base() -> dict:
    """The base of every kind of PR: it has the release, the Story to accept and the card to close."""
    board = scope._base()
    closeout._card(board, RELEASE).update(
        strategy="Canary", healthChecks="Green", includes=[TASK], rolloutPercent=5, featureFlags=["flag"])
    board["items"] += [closeout._backlog_story(closeout.SA), closeout._child("PD-T-33", closeout.SA)]
    return board


def _released(board: dict) -> None:
    closeout._card(board, RELEASE).update(status="Deploying", light="Green", updatedAt=T2)
    closeout._card(board, RELEASE)["history"] = [{"at": T2, "to": "Deploying"}]


# title, branch, label of this kind of PR, what it changes, files besides the board
KINDS: dict[str, tuple[str, str, str, Callable[[dict], object], tuple[str, ...]]] = {
    "task": (TITLE, "fix/work", "", scope._in_review, ("README.md",)),
    "board only": (TITLE, "fix/work", "", lambda b: closeout._card(b, TASK).update(
        status="In Review", light="Green", tdd="Green", updatedAt=T2, scenarioIds=["A-2"],
        history=[*closeout._card(b, TASK)["history"], {"at": T2, "to": "In Review"}]), ()),
    "closeout": ("chore: close", "chore/close", "board-closeout", lambda b: closeout._close(b, OTHER), ()),
    "story": (f"chore: accept {closeout.SA}", "chore/accept", "", closeout._accept, ()),
    "release": ("chore: release", "release/v1", "", _released, ("CHANGELOG.md",)),
}
LABELS = ["", "spec-change", "story-evidence", "spec-change, story-evidence, guard-change"]
# Every kind of PR sees every board. The label sets take turns, which keeps the gate short; the format is checked
# before any label is read. With BOARD_FORMAT_ALL=1 every board is tried with every label set.
ALL = os.environ.get("BOARD_FORMAT_ALL") == "1"


def _others(value: str) -> dict[str, object]:
    """What may not stand in the place of this text."""
    return {
        "list": [value], "nested list": [[value]], "two": [value, value], "empty list": [], "object": {"value": value},
        "empty object": {}, "number": 1, "zero": 0, "true": True, "false": False, "null": None, "empty": "",
        "case": value.swapcase(), "longer": value + "\u00ad", "line": value + "\n", "space": " " + value,
    }


def _exact_places(board: dict) -> dict[str, tuple[dict, str]]:
    """The fields with fixed options and the IDs, each once, on the cards that the PRs are about."""
    cards = {"task": closeout._card(board, TASK), "other": closeout._card(board, OTHER), "release": closeout._card(board, RELEASE)}
    places = {f"{name}.{field}": (cards[name], field) for name in ("task", "other")
              for field in ("id", "level", "parentId", "status", "light", "tdd", "ci") if field in cards[name]}
    places |= {f"release.{field}": (cards["release"], field)
               for field in ("status", "light", "releaseType", "environment", "strategy", "healthChecks")}
    for name, card_id, scenario_id in (("own", PARENT, "A-2"), ("foreign", ALIEN, "C-1")):
        places |= {f"{name} scenario.{field}": (scope._bdd(board, card_id, scenario_id), field) for field in ("id", "status")}
    return places


def _inexact_boards(head: dict) -> dict[str, dict]:
    boards = {}
    for place, (target, field) in _exact_places(_copy(head)).items():
        for form, value in _others(target[field]).items():
            if field == "parentId" and value is None:
                continue
            board = _copy(head)
            where, name = _exact_places(board)[place]
            where[name] = value
            boards[f"{place} {form}"] = board
    for card_id, field, entry in ((TASK, "scenarioIds", "A-2"), (RELEASE, "includes", TASK)):
        for form, value in _others(entry).items():
            # Inside the list, and in the place of the list.
            for where, whole in (("in", [value]), ("for", value)):
                if where == "for" and form in ("list", "empty list"):
                    continue
                board = _copy(head)
                closeout._card(board, card_id)[field] = whole
                boards[f"{field} {where} {form}"] = board
    for name, card in {
        "new card by case": {**scope._todo(OTHER.lower()), "title": "x"},
        "new card twice": scope._todo(OTHER),
        "new card with a known scenario": {**scope._todo(NEW), "scenarioIds": ["c-1"]},
        "scenario of two Stories": scope._story(NEW, scope._scenario("A-1")),
        "scenario of two Stories by case": scope._story(NEW, scope._scenario("a-1")),
    }.items():
        board = _copy(head)
        board["items"].append(card)
        boards[name] = board
    board = _copy(head)
    closeout._card(board, FAR)["bdd"].append(scope._scenario("b-2"))
    boards["scenario twice by case"] = board
    for name, cards in {
        "new scenarios by case": [scope._story(NEW, scope._scenario("N-1"), scope._scenario("n-1"))],
        "new scenarios of two Stories by case": [scope._story(NEW, scope._scenario("N-1")), scope._story(NEW + "b", scope._scenario("n-1"))],
    }.items():
        board = _copy(head)
        board["items"] += cards
        boards[name] = board
    return boards


def _prepare(repo: Path, kind: str, labels: str) -> tuple[dict, dict]:
    """Commit a PR of this kind that passes; its board and how to run the guard on it."""
    title, ref, label, change, files = KINDS[kind]
    base = _full_base()
    closeout._rebase_fixture(repo, base)
    head = _copy(base)
    change(head)
    for name in files:
        (repo / name).write_text("changed\n", encoding="utf-8")
    closeout._head(repo, head)
    return head, {"title": title, "ref": ref, "labels": ", ".join(x for x in (label, labels) if x)}


@pytest.mark.parametrize("labels", LABELS)
@pytest.mark.parametrize("kind", KINDS)
def test_should_refuse_every_inexact_value_in_every_kind_of_pr(repo: Path, kind: str, labels: str) -> None:
    head, run = _prepare(repo, kind, labels)
    scope._passes(scope._said(repo, **run))
    boards = _inexact_boards(head)
    assert len(boards) > 300
    if not ALL:
        turn = (LABELS.index(labels) + list(KINDS).index(kind)) % len(LABELS)
        boards = dict(list(boards.items())[turn::len(LABELS)])
    answers = closeout._run_boards(repo, boards, **run)
    assert [name for name, (code, _) in answers.items() if code != 1] == []
    assert [name for name, (_, text) in answers.items() if STOPPED not in text] == []


# --- every field of the table ---------------------------------------------------------------------

VALID = {"text": "x", "number": 1, "free": {"any": [1, None]}, "card": PARENT, "scenario": "B-2", "id": "N-9",
         "bdd": scope._scenario("N-9"), "notes": {"text": "x"}, "history": {"at": T1}, "item": scope._todo("PD-T-95"),
         "estimate": {"hours": 1}}
WRONG = {"text": "x", "number": 1, "true": True, "null": None, "list": [], "texts": ["x"], "numbers": [1], "lists": [["x"]],
         "nulls": [None], "object": {"x": "x"}, "objects": [{"x": "x"}]}


def _valid(kind: object) -> object:
    if isinstance(kind, list):
        return kind[0]
    return [VALID[kind[1:-1]]] if kind.startswith("[") else VALID[kind.rstrip("?")]


def _holder(board: dict, shape: str) -> dict:
    if shape == "board":
        return board
    if shape == "bdd":
        return scope._bdd(board, FAR, "B-2")
    card = closeout._card(board, scope.TODO)
    if shape == "item":
        return card
    if shape == "estimate":
        return card["estimate"]
    card[shape] = [{"text": "x", "at": T1}]
    return card[shape][0]


def _fits(name: str, kind: object) -> bool:
    """Is this member of WRONG right for this kind after all?"""
    if isinstance(kind, list):
        return False
    return {"text": name == "text", "id": name == "text", "number": name == "number", "card?": name == "null", "free": name == "object",
            }.get(kind, kind.startswith("[") and name == "list" or kind == "[text]" and name == "texts")


def _format_boards(wrong: bool) -> dict[str, dict]:
    boards = {}
    for shape, fields in TABLE.items():
        for field, kind in fields.items():
            values = {n: v for n, v in WRONG.items() if not _fits(n, kind)} if wrong else {"valid": _valid(kind)}
            if not wrong and (shape, field) in {("board", "items"), ("item", "id"), ("item", "level"), ("bdd", "id")}:
                continue  # they change what the others refer to; the base board has them
            for name, value in values.items():
                board = scope._base()
                _holder(board, shape)[field] = value
                if not wrong and shape == "board" and field == "version":
                    value = 1
                boards[f"{shape}.{field} {name}"] = board
            if wrong and field in REQUIRED[shape]:
                board = scope._base()
                del _holder(board, shape)[field]
                boards[f"{shape}.{field} missing"] = board
        for name in ("unknown", "Id", "") if wrong else ():
            board = scope._base()
            _holder(board, shape)[name] = "x"
            boards[f"{shape} unknown {name}"] = board
    return boards


def test_should_refuse_every_other_type_in_every_field(repo: Path) -> None:
    closeout._rebase_fixture(repo, scope._base())
    boards = _format_boards(wrong=True)
    answers = closeout._run_boards(repo, boards, title=TITLE, labels="", ref="fix/work")
    assert len(boards) > 600
    assert [name for name, (_, text) in answers.items() if STOPPED not in text] == []
    # It says where: the name of the field is in the message.
    assert [n for n, (_, text) in answers.items() if (f := n.split()[0].split(".")[-1]) not in text and "unknown" not in n] == []
    numbers = {f"{shape}.{field}" for shape, fields in TABLE.items() for field, kind in fields.items() if kind == "number"}
    assert [n for n, (_, text) in answers.items() if n.split()[0] in numbers and "必須是數字" not in text and not n.endswith("missing")] == []


def test_should_accept_every_field_of_the_table(repo: Path) -> None:
    closeout._rebase_fixture(repo, scope._base())
    answers = closeout._run_boards(repo, _format_boards(wrong=False), title=TITLE, labels="", ref="fix/work")
    assert {name: text for name, (_, text) in answers.items() if STOPPED in text} == {}


# --- the table, the older rules and the real board ------------------------------------------------

def _table_of_the_guard() -> dict[str, dict[str, str]]:
    text = (ROOT / GUARD_DIR / "board-scope.ps1").read_text(encoding="utf-8-sig")
    rows = re.search(r"\$script:SHAPES = .*?@'\n(.*?)\n'@", text, re.S)[1]
    table: dict[str, dict[str, str]] = {}
    for row in rows.split("\n"):
        name, *fields = row.split()
        table.setdefault(name, {}).update(f.split("=", 1) for f in fields)
    return table


def test_should_have_the_same_table_here_and_in_the_guard() -> None:
    there = _table_of_the_guard()
    assert {n: set(f) for n, f in there.items()} == {n: set(f) for n, f in TABLE.items()}
    for shape, fields in TABLE.items():
        for field, kind in fields.items():
            said = there[shape][field]
            assert said.endswith("!") == (field in REQUIRED[shape]), (shape, field)
            if isinstance(kind, str):
                assert said.rstrip("!") == kind, (shape, field)
            else:
                assert said.rstrip("!").isupper(), (shape, field)


def test_should_know_every_field_that_the_older_rules_read() -> None:
    text = (ROOT / GUARD_DIR / "validate-board.ps1").read_text(encoding="utf-8-sig")
    names = set(re.findall(r"(?:Has|Get-V) \$\w+ '(\w+)'", text)) | set(re.findall(r"\$(?:it|sc|n|x|s|d)\['(\w+)'\]", text))
    for loop in re.findall(r"foreach \(\$[kf] in ((?:'\w+',?\s*)+)\)", text):
        names |= set(re.findall(r"\w+", loop))
    assert names - {name for fields in TABLE.values() for name in fields} == set()
    assert len(names) > 40


def test_should_accept_the_real_board(repo: Path) -> None:
    real = json.loads((ROOT / BOARD).read_text(encoding="utf-8"))
    closeout._rebase_fixture(repo, real)
    used = {name for card in real["items"] for name in card}
    assert used <= set(TABLE["item"])
    answers = closeout._run_boards(repo, {"real": real}, title="x", labels="", ref="x")
    assert STOPPED not in answers["real"][1]


# --- what the code compares with -------------------------------------------------------------------

# Operators that fold case, ignore characters or look inside lists do not belong near values of the board.
LOOSE = r"""
param($path)
$errors = $null; $tokens = $null
$tree = [Management.Automation.Language.Parser]::ParseFile($path, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw "$errors" }
$found = [Collections.Generic.List[string]]::new()
$names = '^[IC]?(eq|ne|in|notin|contains|notcontains|like|notlike|match|notmatch|replace|split)$'
foreach ($n in $tree.FindAll({ $true }, $true)) {
  if ($n -is [Management.Automation.Language.BinaryExpressionAst] -and "$($n.Operator)" -match $names) { $found.Add($n.Extent.Text) }
  elseif ($n -is [Management.Automation.Language.HashtableAst]) {
    # A record with names written in the code is fine; a map that is filled later folds case.
    if (-not $n.KeyValuePairs.Count) { $found.Add($n.Extent.Text) }
  }
  elseif ($n -is [Management.Automation.Language.SwitchStatementAst]) { $found.Add('switch') }
  elseif ($n -is [Management.Automation.Language.CommandAst] -and "$($n.GetCommandName())" -match '^(Select-Object|select|Sort-Object|sort|Group-Object|group|Get-Unique|Compare-Object)$' -and $n.Extent.Text -match '-U|Sort|Group|Unique|Compare') { $found.Add($n.Extent.Text) }
}
ConvertTo-Json @($found) -Compress -EscapeHandling EscapeNonAscii
"""
EXCEPTIONS = {
    "board-scope.ps1": [
        r"\$\w+(\[\d\])? -(eq|ne) 0x[0-9A-F]{2}", r"\$bytes\[\d\] -eq 0x[0-9A-F]{2}",  # bytes of the file
        r"\$\w+\.Count -(eq|ne) (\$\w+\.Count|\d+)",  # two numbers of our own
        r"\$null -ne \$\w+", r"@'.*'@ -split '\\r\?\\n'",  # nothing at all; the lines of the table
    ],
    "guard.ps1": [
        r"\$(LASTEXITCODE|ids\.Count) -(eq|ne) \d", r"\$null -(eq|ne) .*",  # exit code, a count, nothing at all
        r"\"\$env:PR_LABELS\" -split ','", r"\"\$names\" -split .*", r"\"\$\(G @\('rev-list'.* -split ' '",  # cut by one character
        r"\$board -replace '\\\\', '/'",  # the path given by the workflow
        r"\$ref -cmatch '.*'",  # start of the branch
        r"\$_ -match '.*'",  # names of files, by extension or folder
        r"\$t -match '.*'", r"\$a -eq \$b", r"\$now\.Values \| Select-Object -Unique", r"Select-Object -Unique",  # versions of the program
    ],
}


@pytest.mark.parametrize("name", EXCEPTIONS)
def test_should_compare_values_of_the_board_only_exactly(tmp_path: Path, name: str) -> None:
    script = tmp_path / "loose.ps1"
    script.write_text(LOOSE, encoding="utf-8")
    out = subprocess.run([PWSH, "-NoProfile", "-File", str(script), str(ROOT / GUARD_DIR / name)], capture_output=True, text=True, encoding="utf-8", check=True)
    found = json.loads(out.stdout)
    assert [x for x in found if not any(re.fullmatch(p, x, re.S) for p in EXCEPTIONS[name])] == []



# A dictionary gives its entry of that name before its property, so names of the board do not meet properties.
MEMBERS = r"""
param($path)
$types = [Collections.Specialized.OrderedDictionary], [Collections.Hashtable], [Collections.Generic.Dictionary[string, object]], [Collections.Generic.SortedDictionary[string, object]]
$names = @($types | ForEach-Object { $_.GetProperties().Name }) + 'Length', 'Key', 'Value'
$tree = [Management.Automation.Language.Parser]::ParseFile($path, [ref]$null, [ref]$null)
$found = foreach ($n in $tree.FindAll({ $args[0] -is [Management.Automation.Language.MemberExpressionAst] }, $true)) {
  if ($n -is [Management.Automation.Language.InvokeMemberExpressionAst]) { continue }
  if ($n.Member -isnot [Management.Automation.Language.StringConstantExpressionAst] -or $n.Member.Value -in $names -or $n.Member.Value -match '^ps') { $n.Extent.Text }
}
ConvertTo-Json @($found) -Compress -EscapeHandling EscapeNonAscii
"""
MEMBER_EXCEPTIONS = {
    "board-scope.ps1": [
        r"\$entry\.(Key|Value)",  # one entry of an enumerator, in the two helpers
        r"\$p\.[vV]alue",  # a property of the JSON document, and a record made here
        r"\$(bytes|hits|known|named|diff|old|n)\.Count", r"\$ctx\.errors\.Count",  # lists; $old and $n in Test-Appended
        r"@\(.*\)\.Count",  # a list made here
        r"\$m\.Length", r"\$(t|card)\['id'\]\.Length",  # length of a text
    ],
    "guard.ps1": [
        r"\$(wrong|errs|other|stories|ids|changed|feat|prot)\.Count", r"@\(.*\)\.Count", r"\(\$card\['scenarioIds'\]\)\.Count",  # lists
        r"\$(now|was)\.(Values|Count)", r"\$_\.(Key|Value)",  # versions of the program, by file name written in the code
    ],
}


@pytest.mark.parametrize("name", MEMBER_EXCEPTIONS)
def test_should_not_read_properties_of_dictionaries(tmp_path: Path, name: str) -> None:
    script = tmp_path / "members.ps1"
    script.write_text(MEMBERS, encoding="utf-8")
    out = subprocess.run([PWSH, "-NoProfile", "-File", str(script), str(ROOT / GUARD_DIR / name)], capture_output=True, text=True, encoding="utf-8", check=True)
    found = json.loads(out.stdout)
    assert len(found) > 10
    assert [x for x in found if not any(re.fullmatch(p, x, re.S) for p in MEMBER_EXCEPTIONS[name])] == []


# --- names that dictionaries and objects have themselves --------------------------------------------

RESERVED = ["Keys", "Values", "Count", "IsReadOnly", "IsFixedSize", "IsSynchronized", "SyncRoot", "Comparer", "Item"]
OWN_NAMES = [*RESERVED, "Length", "Key", "Value", "PSObject", "PSBase", "psbase", "PSAdapted", "PSExtended", "PSTypeNames",
             "GetEnumerator", "Contains", "ToString"]
CONTENT = list({name.lower(): name for name in OWN_NAMES}.values())  # a board has no names that differ only in case
FEW = ["Keys", "Values", "Count", "Length", "PSObject"]  # for the whole guard; the comparison alone gets all of them


def _content(names: list[str]) -> dict:
    """Free content with all these names, each once more inside the entry of its name."""
    return {"x": 1, "plain": {"x": 1}, "list": [{"x": 1, name: []} for name in names],
            **{name: {"x": 1, name: ["x"] if i % 2 else []} for i, name in enumerate(names)}}


def _changed_contents(names: list[str]) -> dict[str, dict]:
    changed = {"value": {**_content(names), "x": 2}, "new": {**_content(names), "y": 1}, "emptied": {}}
    for i, name in enumerate(names):
        for form, edit in {
            "both": lambda c: c[name].update(x=2), "base": lambda c: c[name].pop(name), "gone": lambda c: c.pop(name),
            "head": lambda c: c["plain"].update({name: ["x"]}), "head and value": lambda c: c["plain"].update({name: [], "x": 2}),
            "in a list": lambda c: c["list"][i].update(x=2),
        }.items():
            content = _content(names)
            edit(content)
            changed[f"{name} {form}"] = content
    return changed


@pytest.mark.parametrize("kind", KINDS)
def test_should_notice_changes_beside_any_name(repo: Path, kind: str) -> None:
    def carry(board: dict, content: dict, where: str) -> dict:
        (board if where == "migration" else closeout._card(board, FAR))[where] = content
        return board

    title, ref, label, change, files = KINDS[kind]
    base = carry(carry(_full_base(), _content(FEW), "migration"), _content(FEW), "legacyTask")
    closeout._card(base, FAR)["bdd"] += [scope._scenario(name) for name in FEW]
    base["items"] += [scope._todo(name) for name in FEW if name not in RESERVED]
    closeout._rebase_fixture(repo, base)
    head = _copy(base)
    change(head)
    for name in files:
        (repo / name).write_text("changed\n", encoding="utf-8")
    closeout._head(repo, head)
    run = {"title": title, "ref": ref, "labels": label}
    scope._passes(scope._said(repo, **run))
    boards = {f"{where} {name}": carry(_copy(head), content, where)
              for where in ("migration", "legacyTask") for name, content in _changed_contents(FEW).items()}
    for name in FEW:
        boards[f"scenario {name}"] = _copy(head)
        scope._bdd(boards[f"scenario {name}"], FAR, name)["title"] = "changed"
        boards[f"without scenario {name}"] = _copy(head)
        closeout._card(boards[f"without scenario {name}"], FAR)["bdd"].remove(scope._scenario(name))
        if name not in RESERVED:
            boards[f"card {name}"] = _copy(head)
            closeout._card(boards[f"card {name}"], name)["title"] = "changed"
            boards[f"without card {name}"] = _copy(head)
            boards[f"without card {name}"]["items"].remove(scope._todo(name))
    boards["another card"] = _copy(head)
    closeout._card(boards["another card"], scope.TODO)["title"] = "changed"
    answers = closeout._run_boards(repo, boards, **run)
    assert [name for name, (code, _) in answers.items() if code != 1] == []


@pytest.mark.parametrize("kind", KINDS)
def test_should_refuse_a_card_id_that_maps_use_themselves(repo: Path, kind: str) -> None:
    head, run = _prepare(repo, kind, "spec-change")
    boards = {}
    for name in (*RESERVED, *(n.lower() for n in RESERVED)):
        boards[name] = _copy(head)
        boards[name]["items"].append(scope._todo(name))
    answers = closeout._run_boards(repo, boards, **run)
    assert [name for name, (_, text) in answers.items() if f"{name}.id: " not in text or STOPPED not in text] == []
    # The same with such a card in the base.
    for name in ("Keys", "Values"):
        base = _full_base()
        base["items"].append(scope._todo(name))
        _git_base(repo, base, head)
        scope._refuses(scope._said(repo, **run), f"{name}", STOPPED)


def _git_base(repo: Path, base: dict, head: dict) -> None:
    closeout._rebase_fixture(repo, base)
    closeout._head(repo, head)


SAME = r"""
param($folder, $file)
. "$folder/validate-board.ps1" -Library
. "$folder/board-scope.ps1"
$answers = foreach ($line in [IO.File]::ReadAllLines($file)) {
  $pair = Read-BoardJson $line
  [int](Test-Same $pair[0] $pair[1])
}
ConvertTo-Json @($answers) -Compress
"""


def _same(a: object, b: object) -> bool:
    """Equal JSON, whatever the order of fields."""
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(_same(a[k], b[k]) for k in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(map(_same, a, b))
    return type(a) is type(b) and a == b


def _any_value(dice: random.Random, depth: int = 0) -> object:
    form = dice.randrange(9 if depth < 4 else 5)
    if form == 0:
        return dice.choice([None, True, False])
    if form == 1:
        return dice.randrange(3)
    if form < 5:
        return dice.choice(["", "x", "X", "1", "null", "x\u00ad", "[]", "é", "e\u0301", *OWN_NAMES])
    if form < 7:
        return [_any_value(dice, depth + 1) for _ in range(dice.randrange(4))]
    names = dice.sample([*CONTENT, "", "x", "x\u00ad", "é", "e\u0301", "0", " "], dice.randrange(6))
    return {name: _any_value(dice, depth + 1) for name in names}


def _edited(dice: random.Random, value: object) -> object:
    """A copy with the fields in another order and sometimes one change somewhere."""
    if isinstance(value, dict) and value:
        names = dice.sample(list(value), len(value))
        chosen = dice.choice(names)
        return {n: _edited(dice, value[n]) if n == chosen else _copy(value[n]) for n in names if n != chosen or dice.random() < 0.9}
    if isinstance(value, list) and value and dice.random() < 0.9:
        place = dice.randrange(len(value))
        return [_edited(dice, v) if i == place else v for i, v in enumerate(value)]
    return value if dice.random() < 0.5 else _any_value(dice, 3)


def test_should_compare_like_an_independent_comparison(tmp_path: Path) -> None:
    dice = random.Random(477)
    pairs = []
    for _ in range(3000):
        value = {"x": _any_value(dice), **{dice.choice(CONTENT): _any_value(dice)}}
        pairs.append((value, _edited(dice, value)))
    expected = [int(_same(a, b)) for a, b in pairs]
    assert 500 < sum(expected) < 2500
    for content in _changed_contents(CONTENT).values():
        pairs += [(_content(CONTENT), content), (content, _content(CONTENT))]
        expected += [0, 0]
    (tmp_path / "same.ps1").write_text(SAME, encoding="utf-8")
    (tmp_path / "pairs.txt").write_text("\n".join(json.dumps(pair) for pair in pairs), encoding="utf-8")
    out = subprocess.run([PWSH, "-NoProfile", "-File", str(tmp_path / "same.ps1"), str(ROOT / GUARD_DIR), str(tmp_path / "pairs.txt")],
                         capture_output=True, text=True, check=True)
    answers = json.loads(out.stdout)
    assert len(answers) == len(pairs)
    wrong = [(pair, answer) for pair, answer, right in zip(pairs, answers, expected) if answer != right]
    assert wrong == [], f"{len(wrong)} of {len(pairs)}"


@pytest.mark.parametrize("where", ["migration", "legacyTask"])
@pytest.mark.parametrize("content", [
    '{"in": {"a": 1, "a": 2}}', '{"in": [[{"a": 1, "A": 2}]]}', '{"Keys": {"b": 1, "B": 1}}',
    '{"a": 12345678901234567}', '{"in": [1e3]}', '{"Keys": 0.1234567890123456}', '{"a": 1E400}',
])
def test_should_refuse_free_content_that_is_not_exact(repo: Path, where: str, content: str) -> None:
    head, run = _prepare(repo, "task", "")
    (head if where == "migration" else closeout._card(head, FAR))[where] = "HERE"
    (repo / BOARD).write_text(json.dumps(head).replace('"HERE"', content), encoding="utf-8")
    scope._refuses(scope._said(repo, **run), STOPPED)


@pytest.mark.parametrize("number", ["12345678901234567", "1e1"])
def test_should_refuse_a_field_with_a_number_that_is_not_exact(repo: Path, number: str) -> None:
    head, run = _prepare(repo, "task", "")
    closeout._card(head, FAR)["hours"] = "HERE"
    (repo / BOARD).write_text(json.dumps(head).replace('"HERE"', number), encoding="utf-8")
    scope._refuses(scope._said(repo, **run), f"{FAR}.hours: 數字最多 15 位", STOPPED)


# --- small changes in the kinds of PR that only change the board ------------------------------------

@pytest.mark.parametrize("kind", ["board only", "closeout", "story"])
@pytest.mark.parametrize("change", [
    lambda b: b.update(project=b["project"] + "\u00ad"),
    lambda b: closeout._card(b, scope.TODO).update(title=scope.TODO + "\u00ad"),
    lambda b: [c["notes"][0].update(text=c["notes"][0]["text"] + "\u00ad") for c in b["items"] if c.get("notes")],
    lambda b: [c["history"][0].update(by=c["history"][0]["by"] + "\u00ad") for c in b["items"] if c.get("history")],
], ids=["project", "title", "notes", "history"])
def test_should_notice_every_changed_character(repo: Path, kind: str, change: Callable[[dict], object]) -> None:
    head, run = _prepare(repo, kind, "")
    change(head)
    closeout._write_board(repo, head)
    scope._refuses(scope._said(repo, **run))


# --- titles, branches and labels -------------------------------------------------------------------

AROUND = [
    "{}", "[{}]", "({})", "\"{}\"", "'{}'", "`{}`", "<{}>", "{{{}}}", "{}.", "{}!", "{}-work", "x_{}_y", "#{}", "{};",
    "x\u200b{}\u200bx", "x\u00ad{}", "{}\ufe0f", "「{}」", "（{}）", "、{}。", "*{}*", "{}+", "@{}", "|{}|", "follow-up-{}", "{}=", "&{}&", "…{}…",
]

OTHERS = [
    OTHER, OTHER.lower(), OTHER.replace("T", "T\u200b"), OTHER.replace("02", "0\u00ad2"), OTHER.replace("02", "0\ufe0f2"),
    OTHER.replace("-", "\u2011"), OTHER.replace("-", "_"), "".join(chr(ord(c) + 0xFEE0) for c in OTHER),
]


def _names_of_two(around: str, other: str) -> list[tuple[str, str]]:
    """Titles and branches that name both Tasks."""
    named = around.format(other)
    joined = f"feat: {TASK}{' ' if named[0].isalnum() else ''}{named}"
    return [(f"{TITLE} {named}", "fix/work"), (f"{named} {TITLE}", "fix/work"), (TITLE, f"fix/{named}"),
            (f"feat: {named}", f"feature/{TASK}-work"), (joined, "x")]


FIND = r"""
param($folder, $file)
. "$folder/validate-board.ps1" -Library
. "$folder/board-scope.ps1"
$input_ = Get-Content -LiteralPath $file -Raw | ConvertFrom-Json -AsHashtable
$wrong = foreach ($x in $input_.names) { if (-not (Find-PrTask $input_.cards $x[0] $x[1]).errors.Count) { $x -join ' | ' } }
ConvertTo-Json @($wrong) -Compress -EscapeHandling EscapeNonAscii
"""


def test_should_refuse_two_tasks_whatever_is_around_them(tmp_path: Path) -> None:
    names = [pair for around in AROUND for other in OTHERS for pair in _names_of_two(around, other)]
    (tmp_path / "find.ps1").write_text(FIND, encoding="utf-8")
    (tmp_path / "names.json").write_text(json.dumps({"cards": scope._base()["items"], "names": names}), encoding="utf-8")
    out = subprocess.run([PWSH, "-NoProfile", "-File", str(tmp_path / "find.ps1"), str(ROOT / GUARD_DIR), str(tmp_path / "names.json")],
                         capture_output=True, text=True, check=True)
    assert json.loads(out.stdout) == []


@pytest.mark.parametrize("around", ["\"{}\"", "{}.", "「{}」"])
def test_should_refuse_a_pr_that_names_two_tasks(repo: Path, around: str) -> None:
    _prepare(repo, "task", "")
    for title, ref in _names_of_two(around, OTHER.lower()):
        scope._refuses(scope._said(repo, title=title, ref=ref, labels=""), "只能寫同一張 Task，現在寫了：")


def test_should_take_an_id_inside_a_longer_id_for_the_longer_one(repo: Path) -> None:
    base = _full_base()
    base["items"] += [scope._todo("PD-T"), scope._todo("PD-T-01-B"), scope._story("PD-T-01-S", scope._scenario("N-1"))]
    closeout._rebase_fixture(repo, base)
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    closeout._head(repo, scope._in_review(_copy(base)))
    for title, ref, good in ((TITLE, f"fix/{TASK}", True), (f"{TITLE} PD-T-01-S", "x", True), (f"{TITLE} PD-T-01-B", "x", False),
                             (f"{TITLE} PD-T", "x", False), (TITLE, "fix/pd-t-01-b-x", False)):
        said = scope._said(repo, title=title, ref=ref, labels="")
        assert said.startswith("0\n" if good else "1\n"), (title, ref, said)


@pytest.mark.parametrize("label", ["Spec-Change", "spec-change\u00ad", "spec_change", "spec-change story-evidence"])
def test_should_take_labels_only_as_they_are_written(repo: Path, label: str) -> None:
    def change(board: dict) -> None:
        scope._add(scope._todo(NEW))(board)

    scope._refuses(scope._guard(repo, change, labels=label), f"{NEW}: 一般 Task PR 不可新增自己以外的卡片")


@pytest.mark.parametrize("label", ["Board-Closeout", "board-closeout\u00ad"])
def test_should_close_only_with_the_exact_label(repo: Path, label: str) -> None:
    _, run = _prepare(repo, "closeout", "")
    scope._passes(scope._said(repo, **run))
    scope._refuses(scope._said(repo, **{**run, "labels": label}), "PR 沒有對應的 Task 卡片")
