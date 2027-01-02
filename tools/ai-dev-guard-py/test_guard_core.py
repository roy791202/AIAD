"""TDD for the pure guard core, faithful to guard.ps1 (.github/ai-dev-guard)."""

from guard_core import GuardContext, evaluate_guard
from factory_config import config_from_mapping


def _board(*items, **root):
    d = {"version": 1, "project": "P", "updatedAt": "2026-12-17T00:00:00Z", "items": list(items)}
    d.update(root)
    return d


def _task(**o):
    it = {"id": "T-1", "level": "Task", "title": "t", "status": "In Review", "light": "Yellow",
          "lightReason": "wip", "tdd": "Green", "scenarioIds": ["SC1"],
          "bdd": [{"id": "SC1", "title": "x", "status": "Green"}]}
    it.update(o)
    return it


def _ctx(board, **o):
    base = dict(
        board=board, base_board=None, title="", ref="feature/T-1-x",
        labels=(), changed=(), base_sha="", test_disable_ok=True, test_disable_output="",
        versions_now={}, versions_base={}, board_path="docs/board.json",
    )
    base.update(o)
    return GuardContext(**base)


def _ev(board, **o):
    return evaluate_guard(_ctx(board, **o))


# ---- happy path -------------------------------------------------------------

def test_clean_pr_passes():
    r = _ev(_board(_task()))
    assert r.passed and r.errors == () and r.card_id == "T-1"


# ---- card binding -----------------------------------------------------------

def test_card_found_by_branch():
    assert _ev(_board(_task(id="T-9")), ref="feature/T-9-slug").card_id == "T-9"


def test_card_found_by_title_when_branch_misses():
    r = _ev(_board(_task(id="T-9")), ref="chore/misc", title="fix [T-9] thing")
    assert r.card_id == "T-9"


def test_no_card_is_an_error():
    r = _ev(_board(_task(id="T-9")), ref="chore/x", title="nothing here")
    assert r.card_id is None
    assert any("沒有對應的 Task 卡片" in e for e in r.errors)


def test_card_lookup_is_case_insensitive():
    assert _ev(_board(_task(id="T-9")), ref="feature/t-9-x").card_id == "T-9"


# ---- card status / tdd / scenarios (case-sensitive) ------------------------

def test_status_must_be_in_review():
    r = _ev(_board(_task(status="In Progress")))
    assert any("必須是 In Review" in e for e in r.errors)


def test_tdd_must_be_green():
    r = _ev(_board(_task(tdd="Red")))
    assert any("TDD 不是 Green" in e for e in r.errors)


def test_scenario_must_be_green():
    b = _board(_task(scenarioIds=["SC1"], bdd=[{"id": "SC1", "title": "x", "status": "Red"}]))
    assert any("情境 SC1 不是 Green" in e for e in _ev(b).errors)


def test_missing_scenario_counts_as_not_green():
    b = _board(_task(scenarioIds=["GONE"], bdd=[{"id": "SC1", "title": "x", "status": "Green"}]))
    assert any("情境 GONE 不是 Green" in e for e in _ev(b).errors)


def test_no_scenario_ids_is_a_warning_not_error():
    b = _board(_task(scenarioIds=[]))
    r = _ev(b)
    assert r.passed
    assert any("沒有列出 scenarioIds" in w for w in r.warnings)


# ---- release skips the card gate -------------------------------------------

def test_release_branch_skips_card_checks():
    # a board whose only task is NOT In Review would normally fail; release skips it
    r = _ev(_board(_task(status="In Progress")), ref="release/1.2.0")
    assert r.is_release
    assert not any("In Review" in e for e in r.errors)
    assert r.card_id is None


def test_hotfix_branch_is_release():
    assert _ev(_board(_task()), ref="hotfix/x").is_release


# ---- board rule delegation --------------------------------------------------

def test_board_rule_errors_are_prefixed():
    bad = _board(_task(), version=2)
    r = _ev(bad, ref="release/1.0.0")  # release to isolate from card noise
    assert any(e.startswith("docs/board.json：") and "version 必須是 1" in e for e in r.errors)


# ---- protected paths + labels ----------------------------------------------

def test_feature_change_needs_spec_change_label():
    r = _ev(_board(_task()), base_sha="abc", changed=("a/x.feature",))
    assert any("spec-change" in e for e in r.errors)


def test_feature_change_ok_with_label():
    r = _ev(_board(_task()), base_sha="abc", changed=("a/x.feature",), labels=("spec-change",))
    assert not any("spec-change" in e for e in r.errors)


def test_workflow_change_needs_guard_change_label():
    r = _ev(_board(_task()), base_sha="abc", changed=(".github/workflows/ci.yml",))
    assert any("guard-change" in e for e in r.errors)


def test_hooks_change_needs_guard_change_label():
    r = _ev(_board(_task()), base_sha="abc", changed=(".ai-hooks/x.ps1",))
    assert any("guard-change" in e for e in r.errors)


def test_ai_dev_guard_change_needs_guard_change_label():
    # faithful to guard.ps1: .github/ai-dev-guard/ is a guard-change protected path
    r = _ev(_board(_task()), base_sha="abc", changed=(".github/ai-dev-guard/guard.ps1",))
    assert any("guard-change" in e for e in r.errors)


# ---- authoritative message text (regression vs stale-snapshot drift) --------

def test_status_message_matches_authoritative_tail():
    r = _ev(_board(_task(status="In Progress")))
    assert any("結案 PR 需由 Owner 加 board-closeout 標籤" in e for e in r.errors)


def test_no_card_message_matches_authoritative_tail():
    r = _ev(_board(_task(id="T-9")), ref="chore/x", title="nothing here")
    assert any("Story 驗收 PR 則標題要包含 Story ID" in e for e in r.errors)


def test_title_id_boundary_accepts_slash_and_colon():
    # broadened boundary set [,/:] from guard.ps1
    assert _ev(_board(_task(id="T-9")), ref="chore/x", title="area/T-9:done").card_id == "T-9"


# ---- test-disable gate ------------------------------------------------------

def test_disable_failure_is_reported_when_base_present():
    r = _ev(_board(_task()), base_sha="abc", test_disable_ok=False, test_disable_output="boom")
    assert any("測試停用檢查失敗" in e and "boom" in e for e in r.errors)


def test_disable_gate_skipped_without_base():
    r = _ev(_board(_task()), base_sha="", test_disable_ok=False, test_disable_output="boom")
    assert not any("測試停用檢查失敗" in e for e in r.errors)


# ---- version consistency + release bump ------------------------------------

def test_version_mismatch_reported():
    r = _ev(_board(_task()), versions_now={"Cargo.toml": "1.0.0", "package.json": "1.0.1"})
    assert any("版本號不一致" in e for e in r.errors)


def test_release_requires_changelog():
    r = _ev(_board(_task()), ref="release/1.2.0", base_sha="abc",
            changed=("src/x.rs",), versions_now={"Cargo.toml": "1.2.0"},
            versions_base={"Cargo.toml": "1.1.0"})
    assert any("CHANGELOG.md" in e for e in r.errors)


def test_release_requires_version_bump():
    r = _ev(_board(_task()), ref="release/1.2.0", base_sha="abc",
            changed=("CHANGELOG.md",), versions_now={"Cargo.toml": "1.2.0"},
            versions_base={"Cargo.toml": "1.2.0"})
    assert any("必須升版號" in e for e in r.errors)


# ---- FactoryConfig override actually changes behaviour ---------------------

def test_custom_release_pattern_changes_release_detection():
    cfg = config_from_mapping({"branch": {"release_pattern": "^ship/"}})
    assert not evaluate_guard(_ctx(_board(_task()), ref="ship/1")).is_release  # default
    r = evaluate_guard(_ctx(_board(_task(status="In Progress")), ref="ship/1"), cfg)
    assert r.is_release and not any("In Review" in e for e in r.errors)


def test_custom_feature_prefix_binds_card():
    cfg = config_from_mapping({"branch": {"feature_prefix": "feat/{id}/"}})
    r = evaluate_guard(_ctx(_board(_task(id="T-9")), ref="feat/T-9/x"), cfg)
    assert r.card_id == "T-9"


def test_custom_protected_path_uses_config_message():
    cfg = config_from_mapping({"protected_paths": [
        {"pattern": "^secret/", "label": "sec", "message": "NOPE {files}"}]})
    r = evaluate_guard(_ctx(_board(_task()), base_sha="abc", changed=("secret/x",)), cfg)
    assert any(e == "NOPE secret/x" for e in r.errors)
    # default .feature rule no longer applies under this custom config
    r2 = evaluate_guard(_ctx(_board(_task()), base_sha="abc", changed=("a.feature",)), cfg)
    assert not any("spec-change" in e for e in r2.errors)


def test_custom_pr_id_match_contains():
    cfg = config_from_mapping({"pr": {"id_match": "contains"}})
    r = evaluate_guard(_ctx(_board(_task(id="T9")), ref="chore/x", title="fixT9now"), cfg)
    assert r.card_id == "T9"
    assert evaluate_guard(_ctx(_board(_task(id="T9")), ref="chore/x", title="fixT9now")).card_id is None


def test_deploy_change_triggers_release_rules():
    base = _board(_task(), {"id": "D-1", "level": "Deployment", "title": "d", "status": "Planned",
                            "light": "Gray", "version": "v1.0.0", "releaseType": "Minor", "environment": "Dev"})
    head = _board(_task(), {"id": "D-1", "level": "Deployment", "title": "d", "status": "Deploying",
                            "light": "Gray", "version": "v1.0.0", "releaseType": "Minor", "environment": "Dev"})
    r = _ev(head, base_board=base, base_sha="abc", changed=("src/x.rs",),
            versions_now={"Cargo.toml": "1.0.0"}, versions_base={"Cargo.toml": "1.0.0"})
    assert any("CHANGELOG.md" in e for e in r.errors)
