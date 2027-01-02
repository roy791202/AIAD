"""PD-CI-GUARD-CLOSEOUT-01 — AI Dev Guard close-out PRs (``board-closeout`` label);
PD-GUARD-STORY-ACCEPT-01 — Story acceptance PRs (Story ID in the title, no Task card).

Each case builds a throwaway git repo with a base board and a head board, runs
``.github/ai-dev-guard/guard.ps1`` under pwsh with the env vars the workflow
passes, and checks the exit code and the reported errors.
"""

from __future__ import annotations

import atexit
import json
import os
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
GUARD_DIR = Path(".github") / "ai-dev-guard"
BOARD = Path("docs") / "board.json"
TASK = "PD-T-01"
OTHER = "PD-T-02"
STORY = "PD-S-01"
CLOSEOUT_TITLE = "chore(board): close out cards (Owner)"

T0 = "2026-11-20T10:00:00+08:00"
T1 = "2026-11-21T10:00:00+08:00"
T2 = "2026-11-25T10:00:00+08:00"

PWSH = shutil.which("pwsh")
if PWSH is None:
    pytest.skip("pwsh (PowerShell 7) not installed: AI Dev Guard tests NOT RUN", allow_module_level=True)  # ci:allow-test-disable: pwsh presence guard (CI ubuntu has pwsh)

WORKERS = 4  # for many boards at once, each with its own copy of the repository
GIT_ID = ("-c", "user.name=t", "-c", "user.email=t@example.invalid")


def _task(task_id: str, level: str = "Task") -> dict:
    card = {
        "id": task_id,
        "level": level,
        "title": f"{level} {task_id}",
        "parentId": "PD-E-01",
        "status": "In Review",
        "light": "Green",
        "createdAt": T0,
        "updatedAt": T1,
        "startedAt": T0,
        "role": "dev-agent",
        "tdd": "Green",
        "ci": "Pending",
        "prUrl": "https://github.com/example/repo/pull/1",
        "notes": [{"at": T1, "by": "dev-agent", "text": "READY_FOR_TDD"}],
        "history": [
            {"at": T0, "from": "new", "to": "In Progress", "by": "dev-agent"},
            {"at": T1, "from": "In Progress", "to": "In Review", "by": "dev-agent"},
        ],
    }
    if level == "Story":
        card["bdd"] = [{"id": "S-01-B01", "title": "scenario", "status": "Green"}]
    else:
        card["hours"] = 1
    return card


def _epic() -> dict:
    return {
        "id": "PD-E-01",
        "level": "Epic",
        "title": "epic",
        "parentId": None,
        "status": "In Review",
        "light": "Green",
        "createdAt": T0,
        "updatedAt": T1,
        "tdd": "Green",
        "history": [{"at": T1, "from": "In Progress", "to": "In Review", "by": "Owner"}],
    }


def _base_board() -> dict:
    return {
        "version": 1,
        "project": "fixture",
        "updatedAt": T1,
        "items": [_epic(), _task(TASK), _task(OTHER), _task(STORY, "Story")],
    }


def _card(board: dict, card_id: str) -> dict:
    return next(it for it in board["items"] if it["id"] == card_id)


def _close(board: dict, card_id: str = TASK) -> dict:
    """Valid In Review -> Done close-out of one card."""
    card = _card(board, card_id)
    card.update(status="Done", light="Blue", ci="Green", updatedAt=T2, completedAt=T2)
    card["notes"].append({"at": T2, "by": "Owner", "text": "TDD_PASS and PR merged"})
    card["history"].append({"at": T2, "from": "In Review", "to": "Done", "by": "Owner"})
    board["updatedAt"] = T2
    return board


def _git(repo: Path, *args: str) -> str:
    out = subprocess.run(["git", *args], cwd=repo, check=True, capture_output=True, text=True, encoding="utf-8")
    return out.stdout.strip()


def _write_board(repo: Path, board: dict) -> None:
    (repo / BOARD).write_text(json.dumps(board, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def _commit(repo: Path, message: str) -> None:
    _git(repo, *GIT_ID, "add", "-A")
    _git(repo, *GIT_ID, "commit", "-q", "--allow-empty", "-m", message)


@pytest.fixture()
def repo(tmp_path: Path) -> Path:
    r = tmp_path / "repo"
    (r / GUARD_DIR).mkdir(parents=True)
    (r / "docs").mkdir()
    (r / "scripts").mkdir()
    for name in ("guard.ps1", "validate-board.ps1", "board-scope.ps1"):
        shutil.copy2(ROOT / GUARD_DIR / name, r / GUARD_DIR / name)
    shutil.copy2(ROOT / "scripts" / "check_added_test_disables.py", r / "scripts" / "check_added_test_disables.py")
    (r / "README.md").write_text("fixture\n", encoding="utf-8")
    _write_board(r, _base_board())
    _git(r, "init", "-q", "-b", "main")
    _git(r, "config", "core.autocrlf", "false")
    _commit(r, "base")
    return r


def _head(repo: Path, board: dict) -> None:
    _write_board(repo, board)
    _commit(repo, "head")


def _rebase_fixture(repo: Path, board: dict) -> None:
    """Replace the base commit's board (for cases that need a different base state)."""
    _write_board(repo, board)
    _commit(repo, "base2")


# One PowerShell process runs the guard for all cases: most of the time of a case went into starting one.
# Every request brings its folder and its complete environment, and guard.ps1 runs in a scope of its own.
WORKER = r"""
$ErrorActionPreference = 'Stop'
while ($null -ne ($line = [Console]::In.ReadLine())) {
  $request = $line | ConvertFrom-Json -AsHashtable
  foreach ($name in @([Environment]::GetEnvironmentVariables().Keys)) { if (-not $request.env.Contains($name)) { [Environment]::SetEnvironmentVariable($name, $null) } }
  foreach ($name in $request.env.Keys) { [Environment]::SetEnvironmentVariable($name, $request.env[$name]) }
  Set-Location -LiteralPath $request.cwd; [Environment]::CurrentDirectory = $request.cwd
  # No boards: the one that is there. Otherwise one after the other in its place.
  $contents = @($null); if ($request.boards) { $contents = @($request.boards) }
  $answers = @(foreach ($content in $contents) {
    if ($null -ne $content) { [IO.File]::WriteAllText($request.board, $content) }
    $text = [Collections.Generic.List[string]]::new(); $global:LASTEXITCODE = 0
    try { & $request.guard *>&1 | ForEach-Object { $text.Add([string]$_) }; $code = $LASTEXITCODE } catch { $text.Add([string]$_); $code = 1 }
    @{ code = $code; text = $text -join "`n" }
  })
  [Console]::Out.WriteLine((ConvertTo-Json -InputObject $answers -Compress -EscapeHandling EscapeNonAscii))
}
"""
_workers: dict[int, subprocess.Popen] = {}


def _ask_worker(request: dict, number: int = 0) -> list[dict]:
    worker = _workers.get(number)
    if worker is None:
        worker = _workers[number] = subprocess.Popen(
            [PWSH, "-NoProfile", "-Command", WORKER],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8", cwd=ROOT,
        )
        atexit.register(_stop_worker, worker)
    worker.stdin.write(json.dumps(request) + "\n")
    worker.stdin.flush()
    line = worker.stdout.readline()
    assert line, "the PowerShell that runs the guard has ended"
    return json.loads(line)


def _stop_worker(worker: subprocess.Popen) -> None:
    worker.stdin.close()  # ends its loop, and it does not hold on to the folder of a test
    worker.wait(timeout=30)


def _guard_env(repo: Path, title: str, labels: str, ref: str, base_sha: str | None) -> dict[str, str]:
    env = os.environ.copy()
    env.update(
        BOARD_PATH=str(BOARD).replace("\\", "/"),
        BASE_SHA=_git(repo, "rev-parse", "HEAD~1") if base_sha is None else base_sha,
        PR_TITLE=title,
        HEAD_REF=ref,
        PR_LABELS=labels,
    )
    return env


def _run_boards(repo: Path, boards: dict[str, dict], *, title: str, labels: str, ref: str) -> dict[str, tuple[int, str]]:
    """Run guard.ps1 with each of these boards in place of the committed one; exit code and output by name."""
    env = _guard_env(repo, title, labels, ref, None)
    texts = [json.dumps(board) for board in boards.values()]
    count = min(WORKERS, len(texts))

    def part(number: int) -> list[dict]:
        copy = Path(shutil.copytree(repo, repo.parent / f"part{number}", dirs_exist_ok=True))
        return _ask_worker({
            "cwd": str(copy), "guard": str(copy / GUARD_DIR / "guard.ps1"), "env": env,
            "board": str(copy / BOARD), "boards": texts[number::count],
        }, number)

    answers: list[dict] = [{}] * len(texts)
    with ThreadPoolExecutor(count) as pool:
        for number, some in enumerate(pool.map(part, range(count))):
            answers[number::count] = some
    assert len(answers) == len(boards)
    return {name: (answer["code"], answer["text"]) for name, answer in zip(boards, answers)}


def _run_guard(repo: Path, *, title: str = CLOSEOUT_TITLE, labels: str = "board-closeout",
               ref: str = "chore/closeout", base_sha: str | None = None,
               own_process: str | None = None) -> subprocess.CompletedProcess:
    """Run guard.ps1. ``own_process``: in a new PowerShell, after this statement."""
    env = _guard_env(repo, title, labels, ref, base_sha)
    guard = str(repo / GUARD_DIR / "guard.ps1")
    if own_process is None:
        answer = _ask_worker({"cwd": str(repo), "guard": guard, "env": env})[0]
        return subprocess.CompletedProcess([guard], answer["code"], answer["text"], "")
    script = f"{own_process}; & '{guard.replace(chr(39), chr(39) * 2)}'; exit $LASTEXITCODE"
    return subprocess.run(
        [PWSH, "-NoProfile", "-Command", script],
        cwd=repo, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace",
    )


def _out(p: subprocess.CompletedProcess) -> str:
    return p.stdout + p.stderr


# --- normal mode (no label) is unchanged ----------------------------------------------------------

def test_should_pass_when_no_label_and_card_in_review(repo: Path) -> None:
    board = _base_board()
    _card(board, TASK)["notes"].append({"at": T2, "by": "dev-agent", "text": "progress"})
    _head(repo, board)
    p = _run_guard(repo, title=f"feat: work ({TASK})", labels="")
    assert p.returncode == 0, _out(p)


def test_should_fail_when_no_label_and_card_done(repo: Path) -> None:
    _head(repo, _close(_base_board()))
    p = _run_guard(repo, title=f"chore(board): set {TASK} Done", labels="")
    assert p.returncode == 1, _out(p)
    assert "必須是 In Review" in _out(p)


# --- close-out mode -----------------------------------------------------------------------------

def test_should_pass_when_closeout_of_single_card(repo: Path) -> None:
    _head(repo, _close(_base_board()))
    p = _run_guard(repo)
    assert p.returncode == 0, _out(p)
    assert "PR 沒有對應的 Task 卡片" not in _out(p)


def test_should_pass_when_closeout_label_among_other_labels(repo: Path) -> None:
    _head(repo, _close(_base_board()))
    p = _run_guard(repo, labels="docs, board-closeout")
    assert p.returncode == 0, _out(p)


def test_should_pass_when_closeout_of_multiple_cards(repo: Path) -> None:
    board = _close(_base_board())
    _close(board, OTHER)
    _close(board, STORY)
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 0, _out(p)


def test_should_fail_when_closeout_label_and_other_file_changed(repo: Path) -> None:
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    _head(repo, _close(_base_board()))
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert "board-closeout PR 只能修改 docs/board.json（另改了：README.md）" in _out(p)
    assert "必須是 In Review" not in _out(p), "must not fall back to normal mode"


def test_should_fail_when_closeout_base_status_not_in_review(repo: Path) -> None:
    base = _base_board()
    _card(base, TASK)["status"] = "In Progress"
    _rebase_fixture(repo, base)
    board = json.loads(json.dumps(base))
    _close(board)
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: " in _out(p) and "In Review" in _out(p)


def test_should_fail_when_closeout_base_tdd_not_green(repo: Path) -> None:
    base = _base_board()
    _card(base, TASK)["tdd"] = "Red"
    _rebase_fixture(repo, base)
    board = json.loads(json.dumps(base))
    _close(board)
    _card(board, TASK)["tdd"] = "Green"
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: " in _out(p) and "tdd" in _out(p)


def test_should_fail_when_closeout_head_not_done(repo: Path) -> None:
    board = _base_board()
    _card(board, TASK).update(ci="Green", updatedAt=T2)
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: " in _out(p) and "Done" in _out(p)


def test_should_fail_when_closeout_missing_completed_at(repo: Path) -> None:
    board = _close(_base_board())
    _card(board, TASK).pop("completedAt")
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: " in _out(p) and "completedAt" in _out(p)


@pytest.mark.parametrize(("field", "value"), [("title", "renamed"), ("prUrl", "https://example.invalid/2"), ("hours", 9)])
def test_should_fail_when_closeout_changes_disallowed_field(repo: Path, field: str, value: object) -> None:
    board = _close(_base_board())
    _card(board, TASK)[field] = value
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: 結案時不可修改欄位 {field}" in _out(p)


def test_should_pass_when_closeout_changes_allowed_fields(repo: Path) -> None:
    board = _close(_base_board())
    _card(board, TASK).update(approvedBy="Owner", lightReason="closed")
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 0, _out(p)


def test_should_fail_when_closeout_rewrites_old_note(repo: Path) -> None:
    board = _close(_base_board())
    _card(board, TASK)["notes"][0]["text"] = "rewritten"
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: " in _out(p) and "notes" in _out(p)


def test_should_fail_when_closeout_drops_old_history(repo: Path) -> None:
    board = _close(_base_board())
    del _card(board, TASK)["history"][0]
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: " in _out(p) and "history" in _out(p)


def test_should_fail_when_closeout_level_is_epic(repo: Path) -> None:
    board = _base_board()
    epic = _card(board, "PD-E-01")
    epic.update(status="Done", light="Blue", updatedAt=T2, completedAt=T2)
    epic["history"].append({"at": T2, "from": "In Review", "to": "Done", "by": "Owner"})
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert "PD-E-01: " in _out(p)


def test_should_fail_when_closeout_adds_card(repo: Path) -> None:
    board = _close(_base_board())
    board["items"].append(_task("PD-T-99"))
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert "PD-T-99: " in _out(p)


def test_should_fail_when_closeout_removes_card(repo: Path) -> None:
    board = _close(_base_board())
    board["items"] = [it for it in board["items"] if it["id"] != OTHER]
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{OTHER}: " in _out(p)


@pytest.mark.parametrize(("field", "value"), [
    ("project", "renamed"),
    ("version", 2),
    ("migration", {"source": "x"}),
])
def test_should_fail_when_closeout_changes_top_level_field(repo: Path, field: str, value: object) -> None:
    board = _close(_base_board())
    board[field] = value
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"board-closeout 不可修改看板最上層欄位：{field}" in _out(p)


def test_should_fail_when_closeout_removes_top_level_field(repo: Path) -> None:
    base = _base_board()
    base["migration"] = {"source": "x"}
    _rebase_fixture(repo, base)
    board = _close(json.loads(json.dumps(base)))
    del board["migration"]
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert "board-closeout 不可修改看板最上層欄位：migration" in _out(p)


def test_should_pass_when_closeout_changes_only_top_level_updated_at(repo: Path) -> None:
    board = _close(_base_board())
    assert board["updatedAt"] == T2
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 0, _out(p)
    assert "最上層欄位" not in _out(p)


def test_should_fail_when_closeout_label_and_no_card_changed(repo: Path) -> None:
    board = _base_board()
    board["updatedAt"] = T2
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert "board-closeout PR 沒有結案任何卡片" in _out(p)


# --- the guard itself is an enforcement path ------------------------------------------------------

def _touch_guard_and_progress(repo: Path) -> None:
    with (repo / GUARD_DIR / "guard.ps1").open("a", encoding="utf-8") as f:
        f.write("\n# touched\n")
    board = _base_board()
    _card(board, TASK)["notes"].append({"at": T2, "by": "dev-agent", "text": "progress"})
    _head(repo, board)


def test_should_fail_when_guard_changed_without_guard_change_label(repo: Path) -> None:
    _touch_guard_and_progress(repo)
    p = _run_guard(repo, title=f"ci: guard ({TASK})", labels="")
    assert p.returncode == 1, _out(p)
    assert "guard-change" in _out(p)


def test_should_pass_when_guard_changed_with_guard_change_label(repo: Path) -> None:
    _touch_guard_and_progress(repo)
    p = _run_guard(repo, title=f"ci: guard ({TASK})", labels="guard-change")
    assert p.returncode == 0, _out(p)


# --- PD-CI-GUARD-HARDEN-01 D4: approvedBy must be non-empty and not a dev agent ------------------

@pytest.mark.parametrize("value", ["dev-agent", "開發代理 (Claude)", "", "   "])
def test_should_fail_when_closeout_sets_invalid_approved_by(repo: Path, value: object) -> None:
    board = _close(_base_board())
    _card(board, TASK)["approvedBy"] = value
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: 結案時 approvedBy 必須是非空字串，且不可以是開發代理" in _out(p)


def test_should_fail_when_closeout_sets_an_approved_by_that_is_no_text(repo: Path) -> None:
    board = _close(_base_board())
    _card(board, TASK)["approvedBy"] = 123
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}.approvedBy: 必須是文字" in _out(p)


def test_should_fail_when_closeout_removes_approved_by(repo: Path) -> None:
    base = _base_board()
    _card(base, TASK)["approvedBy"] = "Owner"
    _rebase_fixture(repo, base)
    board = _close(json.loads(json.dumps(base)))
    del _card(board, TASK)["approvedBy"]
    _head(repo, board)
    p = _run_guard(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: 結案時 approvedBy 必須是非空字串，且不可以是開發代理" in _out(p)


def test_should_pass_when_closeout_keeps_unchanged_approved_by(repo: Path) -> None:
    base = _base_board()
    _card(base, TASK)["approvedBy"] = "Owner"
    _rebase_fixture(repo, base)
    _head(repo, _close(json.loads(json.dumps(base))))
    p = _run_guard(repo)
    assert p.returncode == 0, _out(p)


# --- PD-GUARD-STORY-ACCEPT-01: Story acceptance PRs (no Task card, Story ID in the title) ----------
# Rules come from the BASE board (Story not yet In Review/Done, bdd all Green, every descendant Done);
# the head may only move the named Stories to In Review (Test-StoryAcceptance).

SA = "PD-S-02"
SB = "PD-S-03"
CHILD = "PD-T-03"
CHILD_B = "PD-T-04"
GRANDCHILD = "PD-T-05"


def _done(card: dict) -> dict:
    card.update(status="Done", light="Blue", ci="Green", updatedAt=T1, completedAt=T1)
    card["history"].append({"at": T1, "from": "In Review", "to": "Done", "by": "Owner"})
    return card


def _backlog_story(story_id: str) -> dict:
    return {
        "id": story_id,
        "level": "Story",
        "title": f"Story {story_id}",
        "parentId": "PD-E-01",
        "status": "Backlog",
        "light": "Gray",
        "createdAt": T0,
        "updatedAt": T0,
        "tdd": "None",
        "bdd": [
            {"id": f"{story_id}-B01", "title": "scenario 1", "status": "Green"},
            {"id": f"{story_id}-B02", "title": "scenario 2", "status": "Green"},
        ],
        "notes": [],
        "history": [{"at": T0, "from": "new", "to": "Backlog", "by": "PM"}],
    }


def _child(task_id: str, parent: str) -> dict:
    card = _done(_task(task_id))
    card["parentId"] = parent
    return card


def _open_child(task_id: str, parent: str) -> dict:
    card = _task(task_id)  # In Review, tdd Green
    card["parentId"] = parent
    return card


def _story_base() -> dict:
    """Base board: two Backlog Stories, each with one Done child Task."""
    board = _base_board()
    board["items"] += [_backlog_story(SA), _child(CHILD, SA), _backlog_story(SB), _child(CHILD_B, SB)]
    return board


def _accept(board: dict, story_id: str = SA) -> dict:
    """Independent Story acceptance: Backlog -> In Review, light Green, tdd Green."""
    card = _card(board, story_id)
    card.update(status="In Review", light="Green", tdd="Green", updatedAt=T2)
    card["notes"].append({"at": T2, "by": "story-acceptance-agent", "text": "TDD_PASS (Story acceptance)"})
    card["history"].append({"at": T2, "from": card["history"][-1]["to"], "to": "In Review", "by": "story-acceptance-agent"})
    board["updatedAt"] = T2
    return board


def _copy(board: dict) -> dict:
    return json.loads(json.dumps(board))


def _story_repo(repo: Path, base: dict | None = None) -> dict:
    """Rebase the fixture onto a Story base board and return a fresh copy to edit as head."""
    base = base or _story_base()
    _rebase_fixture(repo, base)
    return _copy(base)


def _run_story(repo: Path, title: str = f"chore(board): {SA} to In Review (Story acceptance)",
               **kw: object) -> subprocess.CompletedProcess:
    return _run_guard(repo, title=title, labels="", ref="claude/story-accept", **kw)


# happy paths

def test_should_pass_when_story_acceptance_pr_meets_all_conditions(repo: Path) -> None:
    _head(repo, _accept(_story_repo(repo)))
    p = _run_story(repo)
    assert p.returncode == 0, _out(p)
    assert f"對應 Story 卡片：{SA}" in _out(p)
    assert "PR 沒有對應的 Task 卡片" not in _out(p)


def test_should_pass_when_story_acceptance_pr_names_two_stories(repo: Path) -> None:
    _head(repo, _accept(_accept(_story_repo(repo)), SB))
    p = _run_story(repo, title=f"chore(board): {SA}, {SB} to In Review")
    assert p.returncode == 0, _out(p)
    assert f"對應 Story 卡片：{SA}" in _out(p) and f"對應 Story 卡片：{SB}" in _out(p)


def test_should_pass_when_story_acceptance_pr_sets_allowed_fields(repo: Path) -> None:
    board = _accept(_story_repo(repo))
    _card(board, SA).update(ci="Green", lightReason="accepted")
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 0, _out(p)


def test_should_pass_when_story_base_status_is_todo(repo: Path) -> None:
    base = _story_base()
    _card(base, SA).update(status="Todo")
    _card(base, SA)["history"].append({"at": T1, "from": "Backlog", "to": "Todo", "by": "PM"})
    _head(repo, _accept(_story_repo(repo, base)))
    p = _run_story(repo)
    assert p.returncode == 0, _out(p)


# head-side conditions

def test_should_fail_when_second_story_in_title_is_not_accepted(repo: Path) -> None:
    _head(repo, _accept(_story_repo(repo)))
    p = _run_story(repo, title=f"chore(board): {SA}/{SB} to In Review")
    assert p.returncode == 1, _out(p)
    assert f"{SB}: Story 驗收後狀態必須是 In Review（目前是 Backlog）" in _out(p)


def test_should_fail_when_story_not_in_review(repo: Path) -> None:
    board = _story_repo(repo)
    _card(board, SA)["notes"].append({"at": T2, "by": "story-acceptance-agent", "text": "progress"})
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: Story 驗收後狀態必須是 In Review（目前是 Backlog）" in _out(p)


def test_should_fail_when_story_tdd_not_green(repo: Path) -> None:
    board = _accept(_story_repo(repo))
    _card(board, SA)["tdd"] = "Red"
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: Story 驗收後 tdd 必須是 Green" in _out(p)


def test_should_fail_when_story_status_changes_without_full_id_in_title(repo: Path) -> None:
    _head(repo, _accept(_accept(_story_repo(repo)), SB))
    p = _run_story(repo, title=f"chore(board): {SA}/-03 to In Review")
    assert p.returncode == 1, _out(p)
    assert f"{SB}: Story 驗收 PR 不可修改未列在標題的卡片" in _out(p)


def test_should_fail_when_story_acceptance_pr_changes_other_files(repo: Path) -> None:
    board = _accept(_story_repo(repo))
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert "Story 驗收 PR 只能修改 docs/board.json（另改了：README.md）" in _out(p)


# B-1: conditions are read from the BASE board (probes B, D)

def test_should_fail_when_child_closed_in_same_pr(repo: Path) -> None:
    """Probe B: child In Review at base, closed in the same PR as the Story acceptance."""
    base = _story_base()
    base["items"] = [it for it in base["items"] if it["id"] != CHILD] + [_open_child(CHILD, SA)]
    board = _story_repo(repo, base)
    _close(board, CHILD)
    _accept(board)
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 的子孫卡 {CHILD} 是 In Review，Story 驗收前所有子孫卡必須是 Done" in _out(p)
    assert f"{CHILD}: Story 驗收 PR 不可修改未列在標題的卡片" in _out(p)


def test_should_fail_when_bdd_flipped_green_in_same_pr(repo: Path) -> None:
    """Probe D: a scenario Red at base and flipped Green in the PR."""
    base = _story_base()
    _card(base, SA)["bdd"][1]["status"] = "Red"
    board = _story_repo(repo, base)
    _card(board, SA)["bdd"][1]["status"] = "Green"
    _accept(board)
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 的 BDD 情境 {SA}-B02 不是 Green" in _out(p)
    assert f"{SA}: Story 驗收時不可修改欄位 bdd" in _out(p)


def test_should_fail_when_story_bdd_entry_not_green_at_base(repo: Path) -> None:
    base = _story_base()
    _card(base, SA)["bdd"][1]["status"] = "Red"
    _rebase_fixture(repo, base)
    _head(repo, _accept(_copy(base)))
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 的 BDD 情境 {SA}-B02 不是 Green" in _out(p)


def test_should_fail_when_story_has_no_bdd_at_base(repo: Path) -> None:
    base = _story_base()
    card = _card(base, SA)
    del card["bdd"]
    card["acceptance"] = ["accepted by hand"]
    _head(repo, _accept(_story_repo(repo, base)))
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 沒有 BDD 情境" in _out(p)


def test_should_fail_when_story_child_not_done_at_base(repo: Path) -> None:
    base = _story_base()
    base["items"] = [it for it in base["items"] if it["id"] != CHILD] + [_open_child(CHILD, SA)]
    _head(repo, _accept(_story_repo(repo, base)))
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 的子孫卡 {CHILD} 是 In Review，Story 驗收前所有子孫卡必須是 Done" in _out(p)


def test_should_fail_when_story_grandchild_not_done_at_base(repo: Path) -> None:
    """N-4: every descendant (not only direct children) must be Done at base."""
    base = _story_base()
    base["items"].append(_open_child(GRANDCHILD, CHILD))
    _head(repo, _accept(_story_repo(repo, base)))
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 的子孫卡 {GRANDCHILD} 是 In Review，Story 驗收前所有子孫卡必須是 Done" in _out(p)


def test_should_fail_when_story_has_no_children(repo: Path) -> None:
    base = _story_base()
    base["items"] = [it for it in base["items"] if it["id"] != CHILD]
    _head(repo, _accept(_story_repo(repo, base)))
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 沒有子卡" in _out(p)


# B-2: the board diff is limited to the named Stories (probes A, C)

def test_should_fail_when_story_pr_also_closes_unrelated_task(repo: Path) -> None:
    """Probe A: Story acceptance that also closes another In Review Task."""
    board = _close(_accept(_story_repo(repo)), OTHER)
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{OTHER}: Story 驗收 PR 不可修改未列在標題的卡片" in _out(p)


def test_should_fail_when_named_story_already_in_review_at_base(repo: Path) -> None:
    """Probe C: a Story already In Review at base is not a free pass for other edits."""
    base = _accept(_story_base())
    board = _story_repo(repo, base)
    _card(board, OTHER)["title"] = "rewritten"
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 的狀態是 In Review，Story 驗收 PR 只能把尚未送審的 Story 移到 In Review" in _out(p)
    assert f"{OTHER}: Story 驗收 PR 不可修改未列在標題的卡片" in _out(p)


def test_should_fail_when_story_pr_deletes_card(repo: Path) -> None:
    board = _accept(_story_repo(repo))
    board["items"] = [it for it in board["items"] if it["id"] not in (SB, CHILD_B)]
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SB}: Story 驗收 PR 不可刪除卡片" in _out(p)


def test_should_fail_when_story_pr_adds_card(repo: Path) -> None:
    board = _accept(_story_repo(repo))
    board["items"].append(_task("PD-T-99"))
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert "PD-T-99: Story 驗收 PR 不可新增卡片" in _out(p)


@pytest.mark.parametrize(("field", "value"), [("title", "renamed"), ("parentId", None), ("estimate", {"storyPoints": 3})])
def test_should_fail_when_story_pr_changes_disallowed_story_field(repo: Path, field: str, value: object) -> None:
    board = _accept(_story_repo(repo))
    _card(board, SA)[field] = value
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: Story 驗收時不可修改欄位 {field}" in _out(p)


def test_should_fail_when_story_pr_rewrites_old_history(repo: Path) -> None:
    board = _accept(_story_repo(repo))
    _card(board, SA)["history"][0]["by"] = "someone else"
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: history 只能追加，不可修改或刪除舊紀錄" in _out(p)


def test_should_fail_when_story_pr_changes_top_level_field(repo: Path) -> None:
    board = _accept(_story_repo(repo))
    board["project"] = "renamed"
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert "Story 驗收 PR 不可修改看板最上層欄位：project" in _out(p)


# N-1: fail closed without a base

def test_should_fail_when_story_pr_has_no_base_sha(repo: Path) -> None:
    _head(repo, _accept(_story_repo(repo)))
    p = _run_story(repo, base_sha="")
    assert p.returncode == 1, _out(p)
    assert "Story 驗收 PR 需要 BASE_SHA 才能比對 base 的看板" in _out(p)


# mapping rules (Task first, separators, case, no match)

def test_should_map_task_first_when_title_has_task_and_story(repo: Path) -> None:
    board = _story_repo(repo)  # Story stays Backlog: it would fail if the guard checked it
    _card(board, TASK)["notes"].append({"at": T2, "by": "dev-agent", "text": "progress"})
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    _head(repo, board)
    p = _run_story(repo, title=f"feat: work ({TASK}) for {SA}")
    assert p.returncode == 0, _out(p)
    assert f"對應卡片：{TASK}" in _out(p)
    assert "對應 Story 卡片" not in _out(p)


def test_should_map_task_when_ids_are_comma_separated(repo: Path) -> None:
    """Probe E / N-2: the Task regex accepts the same separators as the Story regex."""
    board = _story_repo(repo)
    _card(board, TASK)["notes"].append({"at": T2, "by": "dev-agent", "text": "progress"})
    _head(repo, board)
    p = _run_story(repo, title=f"chore: {SA},{TASK}")
    assert p.returncode == 0, _out(p)
    assert f"對應卡片：{TASK}" in _out(p)
    assert "對應 Story 卡片" not in _out(p)


def test_should_not_map_lowercase_story_id(repo: Path) -> None:
    """Probe G / N-3: ID matching is case-sensitive."""
    _head(repo, _accept(_story_repo(repo)))
    p = _run_story(repo, title=f"chore(board): {SA.lower()} to In Review")
    assert p.returncode == 1, _out(p)
    assert "PR 沒有對應的 Task 卡片" in _out(p)
    assert "對應 Story 卡片" not in _out(p)


def test_should_not_map_story_id_prefix(repo: Path) -> None:
    """Probe F: PD-S-020 does not map PD-S-02."""
    _head(repo, _accept(_story_repo(repo)))
    p = _run_story(repo, title=f"chore(board): {SA}0 to In Review")
    assert p.returncode == 1, _out(p)
    assert "PR 沒有對應的 Task 卡片" in _out(p)


def test_should_fail_with_original_error_when_neither_task_nor_story_matches(repo: Path) -> None:
    _head(repo, _accept(_story_repo(repo)))
    p = _run_story(repo, title="chore(board): accept some stories")
    assert p.returncode == 1, _out(p)
    assert "PR 沒有對應的 Task 卡片" in _out(p)


def test_should_not_map_epic_id_in_title(repo: Path) -> None:
    board = _story_repo(repo)
    board["updatedAt"] = T2
    _head(repo, board)
    p = _run_story(repo, title="chore(board): PD-E-01 accepted")
    assert p.returncode == 1, _out(p)
    assert "PR 沒有對應的 Task 卡片" in _out(p)


# --- PD-GUARD-STORY-ACCEPT-02: follow-ups to PR #164 -----------------------------------------------

# G2 (verifier): fail closed when the base board cannot be read

def _drop_base_board(repo: Path) -> None:
    """Make HEAD~1 (the BASE_SHA the harness passes) a commit without docs/board.json."""
    (repo / BOARD).unlink()
    _commit(repo, "base without board")


def test_should_fail_when_story_pr_base_commit_has_no_board(repo: Path) -> None:
    board = _accept(_story_repo(repo))
    _drop_base_board(repo)
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert "Story 驗收 PR 讀不到 base 的 docs/board.json" in _out(p)
    assert f"對應 Story 卡片：{SA}" in _out(p)


def test_should_fail_when_story_pr_base_sha_is_unknown(repo: Path) -> None:
    _head(repo, _accept(_story_repo(repo)))
    p = _run_story(repo, base_sha="0" * 40)
    assert p.returncode == 1, _out(p)
    assert "Story 驗收 PR 讀不到 base 的 docs/board.json" in _out(p)


def test_should_fail_when_story_pr_base_board_is_not_json(repo: Path) -> None:
    board = _accept(_story_repo(repo))
    (repo / BOARD).write_text("{ not json\n", encoding="utf-8")
    _commit(repo, "base with broken board")
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert "Story 驗收 PR 無法比對看板：" in _out(p)


# N-1 (review round 2): Deployment descendants use Planned..Released and never reach Done.
# Decision: a Deployment descendant is not held to Done and does not count as a child,
# but the guard still walks below it, so any Task/Story under a Deployment must be Done.

DEPLOY = "PD-D-01"


def _deployment(dep_id: str, parent: str, status: str = "Planned") -> dict:
    return {
        "id": dep_id,
        "level": "Deployment",
        "title": f"Deployment {dep_id}",
        "parentId": parent,
        "status": status,
        "light": "Gray",
        "createdAt": T0,
        "updatedAt": T0,
        "version": "v1.0.0",
        "releaseType": "Minor",
        "environment": "Staging",
        "history": [{"at": T0, "from": "new", "to": status, "by": "PM"}],
    }


@pytest.mark.parametrize("status", ["Planned", "Deploying", "Verifying", "Rolled Back"])
def test_should_pass_when_story_has_deployment_descendant_not_released(repo: Path, status: str) -> None:
    base = _story_base()
    dep = _deployment(DEPLOY, SA, status)
    if status == "Rolled Back":
        dep.update(light="Red", lightReason="rolled back")
    base["items"].append(dep)
    _head(repo, _accept(_story_repo(repo, base)))
    p = _run_story(repo)
    assert p.returncode == 0, _out(p)
    assert DEPLOY not in _out(p)


def test_should_fail_when_task_under_deployment_descendant_not_done(repo: Path) -> None:
    base = _story_base()
    base["items"] += [_deployment(DEPLOY, SA), _open_child(GRANDCHILD, DEPLOY)]
    _head(repo, _accept(_story_repo(repo, base)))
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 的子孫卡 {GRANDCHILD} 是 In Review，Story 驗收前所有子孫卡必須是 Done" in _out(p)


def test_should_fail_when_story_only_child_is_deployment(repo: Path) -> None:
    base = _story_base()
    base["items"] = [it for it in base["items"] if it["id"] != CHILD]
    base["items"].append(_deployment(DEPLOY, SA))
    _head(repo, _accept(_story_repo(repo, base)))
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA}: base 沒有子卡" in _out(p)


# N-2 (review round 2): card IDs are case-sensitive everywhere on the Story path.
# The board format refuses two IDs that differ only in case, in every kind of PR.

def test_should_fail_when_story_pr_changes_card_with_case_twin(repo: Path) -> None:
    base = _story_base()
    base["items"].append(_task(OTHER.lower()))  # later in items than OTHER
    board = _accept(_story_repo(repo, base))
    _card(board, OTHER)["title"] = "rewritten"
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{OTHER.lower()}.id: ID 重複（不分大小寫）" in _out(p)


def test_should_fail_when_story_descendant_case_twin_not_done(repo: Path) -> None:
    base = _story_base()
    base["items"].append(_open_child(CHILD.lower(), SA))  # CHILD is Done, its case twin is not
    _head(repo, _accept(_story_repo(repo, base)))
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{CHILD.lower()}.id: ID 重複（不分大小寫）" in _out(p)


def test_should_fail_when_story_has_only_case_twin_of_named_story(repo: Path) -> None:
    """A Story card whose ID differs from the named Story only in case is a different card."""
    base = _story_base()
    base["items"].append(_backlog_story(SA.lower()))
    board = _accept(_story_repo(repo, base))
    _accept(board, SA.lower())
    _head(repo, board)
    p = _run_story(repo)
    assert p.returncode == 1, _out(p)
    assert f"{SA.lower()}.id: ID 重複（不分大小寫）" in _out(p)


# --- PD-GUARD-BOARD-ONLY-01: normal-mode board-only PRs are diffed against the base board ----------
# A normal-mode PR (no board-closeout label, not release/hotfix) whose changed files are exactly
# docs/board.json and that maps to an In Review+Green Task may only touch THAT Task: notes/history
# append-only, never move it to Done, never add/delete/modify any other card, top-level only
# updatedAt (Test-BoardTaskUpdate). Code PRs (any non-board file changed): see
# test_ai_dev_guard_board_scope.py.

def _run_normal(repo: Path, title: str = f"chore(board): progress ({TASK})",
                **kw: object) -> subprocess.CompletedProcess:
    return _run_guard(repo, title=title, labels="", ref="chore/board", **kw)


# happy paths (and D4 existing-flow protection)

def test_should_pass_when_board_only_appends_note_to_task(repo: Path) -> None:
    board = _base_board()
    _card(board, TASK)["notes"].append({"at": T2, "by": "dev-agent", "text": "progress"})
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 0, _out(p)
    assert f"對應卡片：{TASK}" in _out(p)


def test_should_pass_when_board_only_verifier_records_tdd_green(repo: Path) -> None:
    """D4: the verifier's board commit (tdd Red->Green + TDD_PASS note) stays allowed."""
    base = _base_board()
    _card(base, TASK)["tdd"] = "Red"
    _rebase_fixture(repo, base)
    board = _copy(base)
    card = _card(board, TASK)
    card.update(tdd="Green", ci="Green", updatedAt=T2)
    card["notes"].append({"at": T2, "by": "verifier", "text": "TDD_PASS"})
    board["updatedAt"] = T2
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 0, _out(p)


def test_should_pass_when_board_only_changes_top_level_updated_at(repo: Path) -> None:
    board = _base_board()
    _card(board, TASK)["notes"].append({"at": T2, "by": "dev-agent", "text": "progress"})
    board["updatedAt"] = T2
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 0, _out(p)


# Code PRs (a non-board file changed) have a check of their own. Until PD-GUARD-BOARD-SCOPE-01
# they had none (D1); the Owner changed that on 2027-01-01.

def test_should_fail_when_code_pr_also_closes_another_card(repo: Path) -> None:
    board = _close(_base_board(), OTHER)  # moves OTHER to Done via the board
    (repo / "README.md").write_text("changed\n", encoding="utf-8")
    _head(repo, board)
    p = _run_normal(repo, title=f"feat: work ({TASK})")
    assert p.returncode == 1, _out(p)
    assert f"{OTHER}.status: 不是對應的 Task" in _out(p)
    assert "不可修改對應以外的卡片" not in _out(p)  # the message of board-only PRs


# attack surface H: board-only PR that mutates ANOTHER card

def test_should_fail_when_board_only_moves_other_card_to_done(repo: Path) -> None:
    board = _close(_base_board(), OTHER)
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 1, _out(p)
    assert f"{OTHER}: " in _out(p) and "不可修改對應以外的卡片" in _out(p)


def test_should_fail_when_board_only_changes_other_card_tdd(repo: Path) -> None:
    board = _base_board()
    _card(board, OTHER)["tdd"] = "Red"
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 1, _out(p)
    assert f"{OTHER}: 只改看板的 PR 不可修改對應以外的卡片（改了：tdd）" in _out(p)


def test_should_fail_when_board_only_deletes_card(repo: Path) -> None:
    board = _base_board()
    board["items"] = [it for it in board["items"] if it["id"] != OTHER]
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 1, _out(p)
    assert f"{OTHER}: 只改看板的 PR 不可刪除卡片" in _out(p)


# attack surface P: board-only PR that adds a NEW In Review+Green Task and names it in the title

def test_should_fail_when_board_only_adds_new_task(repo: Path) -> None:
    board = _base_board()
    board["items"].append(_task("PD-T-99"))
    _head(repo, board)
    p = _run_normal(repo, title="chore(board): add (PD-T-99)")
    assert p.returncode == 1, _out(p)
    assert "PD-T-99: base 看板沒有這張 Task" in _out(p)
    assert "PD-T-99: 只改看板的 PR 不可新增卡片" in _out(p)


# the corresponding Task itself is still constrained (D3)

def test_should_fail_when_board_only_moves_corresponding_task_to_done(repo: Path) -> None:
    board = _close(_base_board(), TASK)
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: " in _out(p) and "不可把對應的 Task 移到 Done" in _out(p)


def test_should_fail_when_board_only_changes_corresponding_disallowed_field(repo: Path) -> None:
    board = _base_board()
    _card(board, TASK)["title"] = "renamed"
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: 只改看板時不可修改欄位 title" in _out(p)


def test_should_fail_when_board_only_rewrites_corresponding_note(repo: Path) -> None:
    board = _base_board()
    _card(board, TASK)["notes"][0]["text"] = "rewritten"
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 1, _out(p)
    assert f"{TASK}: notes 只能追加" in _out(p)


# top-level and D2 / fail-closed

def test_should_fail_when_board_only_changes_top_level_field(repo: Path) -> None:
    board = _base_board()
    _card(board, TASK)["notes"].append({"at": T2, "by": "dev-agent", "text": "progress"})
    board["project"] = "renamed"
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 1, _out(p)
    assert "一般看板 PR 不可修改看板最上層欄位：project" in _out(p)


def test_should_fail_when_board_only_base_commit_has_no_board(repo: Path) -> None:
    """Fail closed: the PR is board-only but the base board cannot be read."""
    board = _base_board()
    _card(board, TASK)["notes"].append({"at": T2, "by": "dev-agent", "text": "progress"})
    _drop_base_board(repo)
    _head(repo, board)
    p = _run_normal(repo)
    assert p.returncode == 1, _out(p)
    assert "只改看板的 PR 讀不到 base 的 docs/board.json" in _out(p)


# verifier blocker: missing BASE_SHA must fail closed, not fall back to the status/tdd-only check.
# Without a base the guard cannot compute the changed files, so it cannot rule out a board-only
# attack and must refuse the Task-mapped PR outright (mirrors the close-out and Story paths).

def test_should_fail_when_board_only_has_no_base_sha(repo: Path) -> None:
    board = _base_board()
    _card(board, TASK)["notes"].append({"at": T2, "by": "dev-agent", "text": "progress"})
    _head(repo, board)
    p = _run_normal(repo, base_sha="")
    assert p.returncode == 1, _out(p)
    assert "只改看板的 PR 需要 BASE_SHA 才能比對 base 的看板" in _out(p)


def test_should_fail_when_board_only_attack_has_no_base_sha(repo: Path) -> None:
    """Attack H with an empty BASE_SHA: moving OTHER to Done must still be blocked."""
    board = _close(_base_board(), OTHER)
    _head(repo, board)
    p = _run_normal(repo, base_sha="")
    assert p.returncode == 1, _out(p)
    assert "只改看板的 PR 需要 BASE_SHA 才能比對 base 的看板" in _out(p)
