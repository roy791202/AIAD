"""PD-GUARD-AIHOOK-01 — the local hooks must load, and must not fail silently.

Each hook runs in a copy inside a temporary repository, with its input on stdin as
the agent tool sends it. The hooks in use on this computer are never touched.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
BOM = b"\xef\xbb\xbf"
# guard.ps1 runs only in CI, with PowerShell 7, and is changed by another task.
HOOK_SCRIPTS = sorted(
    p
    for folder in (".ai-hooks", ".githooks", ".github/ai-dev-guard")
    for p in (ROOT / folder).glob("*.ps1")
    if p.name != "guard.ps1"
)
# Windows PowerShell 5.1 is what the hooks are started with; elsewhere only 7 exists.
SHELL = "powershell" if os.name == "nt" else "pwsh"
SHELLS = [s for s in ("powershell", "pwsh") if shutil.which(s)]
WORKFLOWS = ("pr-gate.yml", "rust-gate.yml", "os-matrix-stub.yml")


def env(**extra: str) -> dict[str, str]:
    kept = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith(("GIT_", "CLAUDE_", "CURSOR_", "AI_AGENT_"))
    }
    return {**kept, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", **extra}


def git(cwd: Path, *args: str) -> str:
    who = ["-c", "user.name=Test", "-c", "user.email=test@example.invalid"]
    done = subprocess.run(
        ["git", *who, *args], cwd=cwd, env=env(), capture_output=True, text=True, encoding="utf-8"
    )
    assert done.returncode == 0, done.stderr
    return done.stdout.strip()


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    """A repository on `main` with a copy of the hooks and a small board."""
    root = tmp_path / "repo 專案"
    (root / "docs").mkdir(parents=True)
    for folder in (".ai-hooks", ".githooks"):
        shutil.copytree(ROOT / folder, root / folder, ignore=shutil.ignore_patterns("logs"))
    (root / "scripts").mkdir()
    shutil.copy(ROOT / "scripts/check_added_test_disables.py", root / "scripts")
    write_board(root, board())
    git(root, "init", "-q", "-b", "main")
    git(root, "add", "docs/board.json", "scripts")
    git(root, "commit", "-q", "-m", "first")
    return root


def board(status: str = "Todo") -> dict:
    at = "2026-01-05T10:00:00+08:00"
    card = {
        "id": "PD-DEMO-01",
        "level": "Task",
        "title": "示範工單「許功蓋」",
        "parentId": None,
        "status": status,
        "light": "Green",
        "createdAt": at,
        "updatedAt": at,
        "tdd": "None",
        "ci": "None",
        "notes": [],
        "history": [{"at": at, "from": "(new)", "to": status, "by": "dev-agent", "note": "建立"}],
    }
    return {"version": 1, "project": "p", "updatedAt": at, "items": [card]}


def write_board(root: Path, data: dict) -> None:
    text = json.dumps(data, ensure_ascii=False, indent=2)
    (root / "docs/board.json").write_text(text, encoding="utf-8")


def run_hook(
    root: Path, event: str, data: object, tool: str = "claude", shell: str = SHELL, **extra: str
) -> tuple[int, dict]:
    text = data if isinstance(data, bytes) else json.dumps(data, ensure_ascii=False).encode()
    script = root / ".ai-hooks/ai-hook.ps1"
    args = [shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(script)]
    where = {"CLAUDE_PROJECT_DIR" if tool == "claude" else "CURSOR_PROJECT_DIR": str(root)}
    done = subprocess.run(
        [*args, "-Tool", tool, "-Event", event],
        input=text,
        cwd=root,
        env=env(**where, **extra),
        capture_output=True,
        timeout=120,
    )
    out = done.stdout.decode("utf-8").strip()
    return done.returncode, json.loads(out) if out else {}


def decision(root: Path, command: str, **kwargs) -> str:
    data = {"tool_name": "Bash", "tool_input": {"command": command}, "cwd": str(root)}
    code, out = run_hook(root, "PreToolUse", data, **kwargs)
    assert code == 0, "any other exit code lets the tool run"
    return out.get("hookSpecificOutput", {}).get("permissionDecision", "none")


def decisions(root: Path, commands: list[str]) -> dict[str, str]:
    with ThreadPoolExecutor(6) as pool:
        return dict(zip(commands, pool.map(lambda c: decision(root, c), commands)))


def log(root: Path) -> str:
    file = root / ".ai-hooks/logs/hooks.log"
    return file.read_text(encoding="utf-8-sig") if file.is_file() else ""


# ---- 1: they load ----


@pytest.mark.parametrize("script", HOOK_SCRIPTS, ids=lambda p: p.relative_to(ROOT).as_posix())
def test_should_mark_scripts_with_other_letters_as_utf8(script: Path) -> None:
    data = script.read_bytes()
    assert data.isascii() or data.startswith(BOM), "Windows PowerShell 5.1 would misread it"


@pytest.mark.parametrize("shell", SHELLS)
def test_should_load_the_board_rules(shell: str) -> None:
    for script in HOOK_SCRIPTS:
        if script.name != "validate-board.ps1":
            continue
        line = f"$ErrorActionPreference='Stop'; . '{script}' -Library; (Get-Command Test-Board).Name"
        done = subprocess.run(
            [shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", line],
            env=env(),
            capture_output=True,
        )
        assert done.stdout.strip() == b"Test-Board", (script, done.stderr[:500])


@pytest.mark.parametrize("shell", SHELLS)
def test_should_let_ordinary_work_pass(repo: Path, shell: str) -> None:
    assert decision(repo, "git status", shell=shell) == "none"
    assert decision(repo, 'git commit -m "git push 說明"', shell=shell) in ("none", "ask")
    data = {"tool_name": "Edit", "tool_input": {"file_path": str(repo / "src/a.py")}}
    assert run_hook(repo, "PreToolUse", data, shell=shell) == (0, {})
    assert "例外" not in log(repo)


@pytest.mark.parametrize("shell", SHELLS)
def test_should_refuse_protected_files(repo: Path, shell: str) -> None:
    for name in (".githooks/check.ps1", ".ai-hooks/config.json", "docs/bdd/a.feature"):
        data = {"tool_name": "Edit", "tool_input": {"file_path": str(repo / name)}}
        code, out = run_hook(repo, "PreToolUse", data, shell=shell)
        assert (code, out["hookSpecificOutput"]["permissionDecision"]) == (0, "deny"), name


@pytest.mark.parametrize("shell", SHELLS)
def test_should_check_a_board_with_chinese_text(repo: Path, shell: str) -> None:
    def write(data: dict) -> dict:
        content = json.dumps(data, ensure_ascii=False, indent=2)
        tool_input = {"file_path": str(repo / "docs/board.json"), "content": content}
        data = {"tool_name": "Write", "tool_input": tool_input}
        code, out = run_hook(repo, "PreToolUse", data, shell=shell)
        assert code == 0
        return out.get("hookSpecificOutput", {})

    assert write(board()) == {}
    # The role is told apart by comparing with the last commit.
    refused = write(board("Done"))
    assert refused["permissionDecision"] == "deny"
    assert "PD-DEMO-01" in refused["permissionDecisionReason"]


# ---- 2: a check that cannot run is no permission ----

DAMAGES = {
    "the rules do not parse": lambda r: (r / ".ai-hooks/validate-board.ps1").write_text("if ("),
    "the rules are gone": lambda r: (r / ".ai-hooks/validate-board.ps1").unlink(),
    "the rules throw": lambda r: (r / ".ai-hooks/validate-board.ps1").write_text("throw 'x'"),
}


@pytest.mark.parametrize("damage", DAMAGES)
def test_should_refuse_when_the_rules_do_not_load(repo: Path, damage: str) -> None:
    DAMAGES[damage](repo)
    assert decision(repo, "git status") == "deny"
    assert "PreToolUse" in log(repo) and "deny" in log(repo)
    # What only comments on finished work never blocks it.
    for event in ("PostToolUse", "Stop"):
        assert run_hook(repo, event, {"tool_input": {}}) == (0, {}), event


@pytest.mark.parametrize("data", [b"", b"{", b"null", b"[]", b"{}"], ids=repr)
def test_should_refuse_input_it_does_not_understand(repo: Path, data: bytes) -> None:
    code, out = run_hook(repo, "PreToolUse", data)
    assert (code, out["hookSpecificOutput"]["permissionDecision"]) == (0, "deny")
    assert "deny" in log(repo)
    assert run_hook(repo, "Stop", data) == (0, {})


def test_should_refuse_when_a_check_throws(repo: Path) -> None:
    script = repo / ".ai-hooks/ai-hook.ps1"
    text = script.read_text(encoding="utf-8-sig")
    changed = re.sub(r"(function Test-Shell\([^{]*\{)", r"\1 throw 'x';", text)
    assert changed != text
    script.write_text(changed, encoding="utf-8-sig")
    assert decision(repo, "git status") == "deny"
    assert "deny" in log(repo)


def test_should_stay_off_when_switched_off(repo: Path) -> None:
    config = repo / ".ai-hooks/config.json"
    data = json.loads(config.read_text(encoding="utf-8"))
    config.write_text(json.dumps({**data, "enabled": False}), encoding="utf-8")
    DAMAGES["the rules are gone"](repo)
    assert decision(repo, "git status") == "none"


# ---- 3: pushing ----

TO_MAIN = [
    "git push origin main",
    "git push origin HEAD:main",
    "git push origin x:refs/heads/main",
    "git push origin refs/heads/main",
    "git push -u origin 'main'",
    'git push origin "HEAD:refs/heads/main"',
    "git push origin feature/a main",
    "git push origin :main",
    "git push --delete origin main",
    "git push origin 'refs/heads/*'",
    "git push origin :",
    "git push --all origin",
    "git push --branches origin",
    "git push --mirror",
    "git push",
    "git push origin",
    "git push origin HEAD",
    "git push origin @",
    "git status && git push origin main",
    "git add -A; git commit -m x; git push origin main",
    "git fetch\ngit push origin main",
    "git push \\\n  origin main",
    "git -c core.pager=cat push origin main",
    "git.exe push origin main",
    "FOO=1 git push origin main",
    'bash -c "git push origin main"',
    "if true; then { git push origin main; }; fi",
    "git push --tags origin main",
]
FORCED = [
    "git push --force origin feature/a",
    "git push -f origin feature/a",
    "git push -uf origin feature/a",
    "git push origin feature/a --force",
    "git push --force-with-lease origin feature/a",
    "git push --force-with-lease=feature/a origin feature/a",
    "git push origin +feature/a",
    "git push origin +HEAD:feature/a",
]
NAMED = [
    "git push origin feature/a",
    "git push -u origin feature/a",
    "git push origin HEAD:refs/heads/feature/a",
    "git push origin main:feature/a",
    "git push origin feature/main",
    "git push origin main-2",
    "cd /somewhere && git push -u origin feature/a 2>&1 | tail -3",
    "git push origin feature/a > out.txt",
    "if true; then { git push origin feature/a; }; fi",
]
UNCLEAR = [
    "git push origin $BRANCH",
    'git push origin "$(git branch --show-current)"',
    "git push origin 'feature/*'",
    "git push origin feature/{a,b}",
    "cd /somewhere && git push",
    "cd /somewhere && git push origin HEAD",
    "git push --unknown origin feature/a",
    "git -c push.default=upstream push origin feature/a",
    "echo feature/a | xargs git push origin",
    'echo "$(git push origin feature/a)"',
    "git push origin feature/a && git push origin $BRANCH",
    # More than a push of a branch.
    "git push origin --delete feature/a",
    "git push origin :feature/a",
    "git push --tags origin",
    "git push origin refs/tags/v1",
]
NO_PUSH = [
    "git stash push -m main",
    "git log main",
    "git fetch origin main",
    "git commit -m 'no push to main'",
]


def test_should_refuse_to_push_to_main(repo: Path) -> None:
    got = decisions(repo, TO_MAIN)
    assert got == dict.fromkeys(TO_MAIN, "deny")


def test_should_refuse_to_force_a_push(repo: Path) -> None:
    got = decisions(repo, FORCED)
    assert got == dict.fromkeys(FORCED, "deny")


def test_should_let_a_named_branch_be_pushed(repo: Path) -> None:
    got = decisions(repo, NAMED)
    assert got == dict.fromkeys(NAMED, "none")


def test_should_ask_when_the_target_is_not_clear(repo: Path) -> None:
    got = decisions(repo, UNCLEAR)
    assert got == dict.fromkeys(UNCLEAR, "ask")


@pytest.mark.parametrize("key", ["push.default", "remote.origin.push", "remote.origin.mirror"])
def test_should_ask_when_the_settings_change_the_target(repo: Path, key: str) -> None:
    values = {"push.default": "upstream", "remote.origin.push": "refs/heads/*:refs/heads/main"}
    git(repo, "config", key, values.get(key, "true"))
    assert decision(repo, "git push origin feature/a") == "ask"


def test_should_not_take_other_commands_for_a_push(repo: Path) -> None:
    got = decisions(repo, NO_PUSH)
    assert got == dict.fromkeys(NO_PUSH, "none")


def test_should_look_at_the_branch_that_is_checked_out(repo: Path, tmp_path: Path) -> None:
    other = tmp_path / "other"
    git(repo, "worktree", "add", "-q", "-b", "feature/a", str(other))
    there = f'git -C "{other}" push'
    assert decision(repo, there) == "ask"
    assert decision(repo, f"{there} origin HEAD") == "none"
    git(repo, "switch", "-q", "--detach")
    git(other, "switch", "-q", "main")
    assert decision(repo, "git push") == "ask", "no branch at all"
    assert decision(repo, there) == "deny"


def test_should_refuse_the_same_in_the_other_tool(repo: Path) -> None:
    for command, expected in (("git push origin main", "deny"), ("git status", "allow")):
        data = {"command": command, "cwd": str(repo)}
        code, out = run_hook(repo, "beforeShellExecution", data, tool="cursor")
        assert (code, out["permission"]) == (0, expected)


# ---- 4: the end of a turn ----


def test_should_not_run_the_tests_at_the_end_of_a_turn(repo: Path) -> None:
    (repo / "package.json").write_text('{"scripts": {"test": "exit 1"}}', encoding="utf-8")
    edited = {"tool_name": "Edit", "tool_input": {"file_path": str(repo / "a.txt")}}
    (repo / "a.txt").write_text("x", encoding="utf-8")
    assert run_hook(repo, "PostToolUse", edited) == (0, {})
    code, out = run_hook(repo, "Stop", {})
    # The cheap checks stay.
    assert (code, out["decision"]) == (0, "block")
    assert "看板" in out["reason"]
    assert "測試失敗" not in out["reason"]
    assert "npm" not in log(repo)
    config = json.loads((ROOT / ".ai-hooks/config.json").read_text(encoding="utf-8"))
    assert config["stopTests"] is False
    # Without the setting as well.
    (repo / ".ai-hooks/config.json").unlink()
    run_hook(repo, "PostToolUse", edited)
    run_hook(repo, "Stop", {})
    assert "npm" not in log(repo)


# ---- git hooks ----


def check(root: Path, shell: str, *args: str, **extra: str) -> tuple[int, str]:
    script = root / ".githooks/check.ps1"
    done = subprocess.run(
        [shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(script), *args],
        cwd=root,
        env=env(**extra),
        capture_output=True,
    )
    return done.returncode, (done.stdout + done.stderr).decode("utf-8", "replace")


@pytest.mark.parametrize("shell", SHELLS)
def test_should_check_a_commit(repo: Path, shell: str) -> None:
    data = board()
    data["items"][0]["title"] = "新標題"
    write_board(repo, data)
    git(repo, "add", "docs/board.json")
    # What git writes on stderr is no failure by itself.
    code, text = check(repo, shell, GIT_TRACE="1")
    assert code == 0, text
    data["items"][0]["status"] = "Nonsense"
    write_board(repo, data)
    git(repo, "add", "docs/board.json")
    code, text = check(repo, shell)
    assert code == 1 and "PD-DEMO-01" in text, text


@pytest.mark.parametrize("shell", SHELLS)
def test_should_refuse_a_commit_that_switches_a_test_off(repo: Path, shell: str) -> None:
    (repo / "tests").mkdir()
    line = "@pytest.mark." + "skip\ndef test_x():\n    pass\n"
    (repo / "tests/test_x.py").write_text(line, encoding="utf-8")
    git(repo, "add", "tests")
    code, text = check(repo, shell)
    assert code == 1 and "tests/test_x.py" in text, text


def test_should_read_what_is_committed_and_not_a_converted_form(repo: Path) -> None:
    """Attributes and settings can make git show something else."""
    good = repo / "good.json"
    shutil.copy(repo / "docs/board.json", good)
    data = board("Nonsense")
    write_board(repo, data)
    (repo / "src").mkdir()
    (repo / "src/a.rs").write_text("fn a() { b().unwrap(); }\n", encoding="utf-8")
    (repo / ".gitattributes").write_text("*.json diff=x\n*.rs -diff\n", encoding="utf-8")
    git(repo, "config", "diff.x.textconv", f"cat '{good.as_posix()}' #")
    git(repo, "add", "docs", "src", ".gitattributes")
    assert "Nonsense" not in git(repo, "show", "--textconv", ":docs/board.json")
    code, text = check(repo, SHELL)
    assert code == 1 and "PD-DEMO-01" in text, text
    assert "src/a.rs" in text, text


def test_should_not_run_another_program_to_compare(repo: Path) -> None:
    (repo / "src").mkdir()
    (repo / "src/a.rs").write_text("fn a() { b().unwrap(); }\n", encoding="utf-8")
    git(repo, "add", "src")
    git(repo, "config", "diff.external", "true")
    assert "src/a.rs" in check(repo, SHELL)[1]


@pytest.mark.parametrize("shell", SHELLS)
def test_should_check_a_commit_message(repo: Path, shell: str) -> None:
    message = repo / "message.txt"
    for text, expected in (("feat(x): 中文說明", 0), ("隨便寫", 1)):
        message.write_text(text, encoding="utf-8")
        code, out = check(repo, shell, "-Mode", "commit-msg", "-MsgFile", str(message))
        assert code == expected, out


@pytest.mark.parametrize("shell", SHELLS)
def test_should_not_load_python_modules_of_the_project(repo: Path, shell: str) -> None:
    """A file next to the script that has the name of a standard module."""
    mark = repo / "loaded.txt"
    (repo / "scripts/tokenize.py").write_text(f"open({str(mark)!r}, 'w')\n", encoding="utf-8")
    check(repo, shell)
    assert not mark.exists()


# ---- 5: Python in the workflows ----


@pytest.mark.parametrize("name", WORKFLOWS)
def test_should_run_project_scripts_in_isolated_mode(name: str) -> None:
    text = (ROOT / ".github/workflows" / name).read_text(encoding="utf-8")
    commands = [ln for ln in text.splitlines() if not ln.lstrip().startswith("#")]
    calls = [ln.strip() for ln in commands if re.search(r"\bpython\b.*\bscripts/", ln)]
    calls += [ln.strip() for ln in commands if re.search(r"\bpython\b.*\s-m (unittest|pytest)\b", ln)]
    assert calls
    assert [c for c in calls if not re.search(r"\bpython -I ", c)] == []


@pytest.mark.parametrize(
    "name, command", [("pr-gate.yml", "scripts/pd_ci_pr_gate.py"), ("rust-gate.yml", "-m pytest")]
)
def test_should_only_load_the_pytest_plugins_that_are_named(name: str, command: str) -> None:
    text = (ROOT / ".github/workflows" / name).read_text(encoding="utf-8")
    steps = [s for s in re.split(r"(?m)^\s+- (?=name:|run:|uses:)", text) if command in s]
    steps = [s for s in steps if re.search(r"(?m)^\s*run:", s)]
    assert steps
    for step in steps:
        assert re.search(r"(?m)^\s+PYTEST_DISABLE_PLUGIN_AUTOLOAD: '1'\s*$", step), step
