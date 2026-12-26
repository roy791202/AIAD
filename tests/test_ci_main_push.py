"""PD-CI-MAIN-PUSH-01: every commit that lands on main gets its own CI result.

Reads the workflow files as text, because CI installs no YAML library. The files keep to
plain block style; anything else fails here rather than being guessed at.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

WORKFLOWS = Path(__file__).resolve().parents[1] / ".github" / "workflows"
#: Required check -> the workflow and job that gives it, its permissions block.
ON_MAIN = {
    "rust-gate.yml": ("rust-windows", None, ["contents: read"]),
    "pr-gate.yml": ("pr-gate", "lint + test subset", None),
}
TRIGGERS = ["pull_request:", "push:", "  branches: [main]", "workflow_dispatch:"]


def _lines(name: str) -> list[str]:
    """The file without comments and blank lines."""
    text = (WORKFLOWS / name).read_text(encoding="utf-8")
    lines = [re.sub(r"(^|\s)#.*$", "", line).rstrip() for line in text.splitlines()]
    return [line for line in lines if line]


def _block(lines: list[str], key: str) -> list[str] | None:
    """What is indented below ``key:``, two spaces less; None without that key."""
    if f"{key}:" not in lines:
        assert not any(line.startswith(f"{key}:") for line in lines), f"{key}: inline value"
        return None
    start = lines.index(f"{key}:") + 1
    end = next((i for i in range(start, len(lines)) if lines[i][0] != " "), len(lines))
    return [line[2:] for line in lines[start:end]]


@pytest.mark.parametrize("name", ON_MAIN)
def test_should_run_for_every_pr_and_every_push_to_main(name: str) -> None:
    # Exactly these: a filter on paths would leave some commits without a result.
    assert _block(_lines(name), "on") == TRIGGERS


@pytest.mark.parametrize("name", ON_MAIN)
def test_should_never_cancel_the_run_of_an_earlier_commit(name: str) -> None:
    # Even without cancel-in-progress, a group drops runs that are still waiting.
    assert not [line for line in _lines(name) if "concurrency" in line]


@pytest.mark.parametrize("name", ON_MAIN)
def test_should_do_the_same_work_whatever_started_it(name: str) -> None:
    text = "\n".join(_lines(name))
    # A push has no PR, so none of these may be needed or decide what is run.
    assert not re.findall(r"github\.|GITHUB_(?!ENV\b)\w+|\bif:", text)


@pytest.mark.parametrize("name", ON_MAIN)
def test_should_keep_check_names_and_permissions(name: str) -> None:
    job, check, permissions = ON_MAIN[name]
    lines = _lines(name)
    jobs = _block(lines, "jobs")
    assert jobs is not None
    assert [line for line in jobs if line[0] != " "] == [f"{job}:"]
    names = [line.strip() for line in jobs if re.match(r"  name:", line)]
    assert names == ([f"name: {check}"] if check else [])
    assert _block(lines, "permissions") == permissions
    assert len([line for line in lines if "permissions" in line]) == int(bool(permissions))
    assert not re.search(r"\bsecrets\b|pull_request_target", "\n".join(lines))


def test_should_leave_the_pr_guard_to_prs() -> None:
    """It checks the PR itself (title, labels, base), which a push does not have."""
    lines = _lines("ai-dev-guard.yml")
    triggers = _block(lines, "on")
    assert triggers is not None
    assert [line for line in triggers if line[0] != " "] == ["pull_request:"]
    assert "github.event.pull_request.base.sha" in "\n".join(lines)
