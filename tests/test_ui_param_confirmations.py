"""Tests for tools/ui_params/check_confirmations.py (UI/UX parameter confirmation sheets)."""
from __future__ import annotations

import copy
import importlib.util
import json
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "check_confirmations", ROOT / "tools" / "ui_params" / "check_confirmations.py"
)
cc = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(cc)


def item(id_="UIP-B1-01", decision=None, target=None):
    return {
        "id": id_, "rules": ["R-UI-02"], "param": "p", "component": "c", "type": "int", "unit": None,
        "current": {"default": 1, "min": 1, "max": 4, "outOfRange": "reject", "source": "x.rs:1"},
        "resolvesConflict": [], "decision": decision, "target": target, "reason": None,
    }


def sheet(items=None, status="DRAFT", approved_by=None, approved_at=None, batch="B1"):
    return {"batch": batch, "title": "t", "status": status, "approvedBy": approved_by,
            "approvedAt": approved_at, "sources": [], "items": items if items is not None else [item()]}


def approved(items):
    return sheet(items, status="APPROVED", approved_by="Owner", approved_at="2026-12-01")


# --- normal ---
def test_should_accept_draft_when_decisions_are_null():
    assert cc.sheet_errors(sheet(), "B1-x.json") == []


def test_should_accept_approved_sheet_when_every_item_decided():
    s = approved([item("UIP-B1-01", "approve"), item("UIP-B1-02", "modify", {"max": 8}),
                  item("UIP-B1-03", "defer"), item("UIP-B1-04", "drop")])
    assert cc.sheet_errors(s, "B1-x.json") == []


def test_should_pass_when_doc_approved_line_points_to_approved_item():
    s = approved([item("UIP-B1-01", "approve")])
    doc = "| R-UI-02 | 已核准 | 正式核准：UIP-B1-01 |"
    assert cc.doc_errors(doc, {"B1": s}) == []


def test_real_repo_sheets_and_doc_are_consistent():
    assert cc.run(ROOT) == []


# --- boundary ---
def test_should_accept_empty_rules_list_when_param_has_no_rule():
    i = item()
    i["rules"] = []
    assert cc.sheet_errors(sheet([i]), "B1-x.json") == []


def test_should_reject_approved_sheet_when_one_item_undecided():
    s = approved([item("UIP-B1-01", "approve"), item("UIP-B1-02", None)])
    assert any("UIP-B1-02" in e for e in cc.sheet_errors(s, "B1-x.json"))


def test_should_ignore_doc_line_when_it_cites_uip_without_approved_word():
    doc = "| R-UI-02 | 待確認 | 見 UIP-B1-01 |"
    assert cc.doc_errors(doc, {"B1": sheet()}) == []


# --- invalid input ---
@pytest.mark.parametrize("bad", ["yes", "", 1, "APPROVE"])
def test_should_reject_unknown_decision_when_value_not_in_enum(bad):
    assert cc.sheet_errors(sheet([item(decision=bad)]), "B1-x.json")


def test_should_reject_modify_when_target_missing():
    s = sheet([item(decision="modify", target=None)])
    assert any("target" in e for e in cc.sheet_errors(s, "B1-x.json"))


def test_should_reject_target_when_decision_is_not_modify():
    s = sheet([item(decision="approve", target={"max": 8})])
    assert any("target" in e for e in cc.sheet_errors(s, "B1-x.json"))


def test_should_reject_id_when_batch_prefix_mismatches():
    assert cc.sheet_errors(sheet([item("UIP-B2-01")]), "B1-x.json")


def test_should_reject_duplicate_ids():
    assert cc.sheet_errors(sheet([item(), item()]), "B1-x.json")


@pytest.mark.parametrize("who", [None, "", "   "])
def test_should_reject_approved_sheet_when_approved_by_blank(who):
    s = approved([item(decision="approve")])
    s["approvedBy"] = who
    assert cc.sheet_errors(s, "B1-x.json")


@pytest.mark.parametrize("when", [None, "", "   "])
def test_should_reject_approved_sheet_when_approved_at_missing(when):
    s = approved([item(decision="approve")])
    s["approvedAt"] = when
    assert any("approvedAt" in e for e in cc.sheet_errors(s, "B1-x.json"))


@pytest.mark.parametrize("who", ["dev-agent", "Claude dev_agent", "DEV AGENT", "開發代理", "開發者 A"])
def test_should_reject_approved_sheet_when_approved_by_is_dev_agent(who):
    s = approved([item(decision="approve")])
    s["approvedBy"] = who
    assert any("approvedBy" in e for e in cc.sheet_errors(s, "B1-x.json"))


@pytest.mark.parametrize("who", ["Owner", "roy (Owner)", "PM (Claude Opus 5.5, preproduction)"])
def test_should_accept_approved_by_when_not_dev_agent(who):
    s = approved([item(decision="approve")])
    s["approvedBy"] = who
    assert cc.sheet_errors(s, "B1-x.json") == []


@pytest.mark.parametrize("bad", [[], "text", 3, None])
def test_should_report_error_when_sheet_top_level_is_not_object(bad):
    errs = cc.sheet_errors(bad, "B1-x.json")
    assert errs and all(isinstance(e, str) for e in errs)


@pytest.mark.parametrize("bad", ["UIP-B1-01", 7, None, ["x"]])
def test_should_report_error_when_item_is_not_object(bad):
    errs = cc.sheet_errors(sheet([bad]), "B1-x.json")
    assert errs and all(isinstance(e, str) for e in errs)


def test_should_report_error_when_current_is_not_object():
    i = item()
    i["current"] = "1..4"
    assert cc.sheet_errors(sheet([i]), "B1-x.json")


@pytest.mark.parametrize("bad", [[], "text", 3])
def test_run_should_report_error_when_sheet_file_is_not_object(tmp_path, bad):
    d = tmp_path / "docs" / "requirements-confirmation" / "ui-parameters"
    d.mkdir(parents=True)
    (d / "B1-x.json").write_text(json.dumps(bad), encoding="utf-8")
    ref = tmp_path / ".agents" / "skills" / "ai-dev-product-tests" / "references"
    ref.mkdir(parents=True)
    (ref / "ui-parameters.md").write_text("| R-UI-02 | 已核准 | UIP-B1-01 |", encoding="utf-8")
    errs = cc.run(tmp_path)
    assert any("B1-x.json" in e for e in errs)


def test_should_reject_unknown_status():
    assert cc.sheet_errors(sheet(status="DONE"), "B1-x.json")


def test_should_reject_missing_current_field():
    i = item()
    del i["current"]["outOfRange"]
    assert cc.sheet_errors(sheet([i]), "B1-x.json")


def test_should_reject_file_name_when_batch_field_differs():
    assert cc.sheet_errors(sheet(batch="B2"), "B1-x.json")


# --- failure ---
def test_should_fail_when_doc_approved_line_points_to_draft_item():
    doc = "| R-UI-02 | 已核准 | 正式核准：UIP-B1-01 |"
    assert cc.doc_errors(doc, {"B1": sheet()})


def test_should_fail_when_doc_approved_line_points_to_deferred_item():
    s = approved([item("UIP-B1-01", "defer")])
    doc = "| R-UI-02 | 已核准 | 正式核准：UIP-B1-01 |"
    assert cc.doc_errors(doc, {"B1": s})


def test_should_fail_when_doc_cites_unknown_uip_id():
    doc = "| R-UI-02 | 已核准 | 正式核准：UIP-B9-01 |"
    assert cc.doc_errors(doc, {"B1": sheet()})


def test_should_report_error_when_json_is_malformed(tmp_path):
    d = tmp_path / "docs" / "requirements-confirmation" / "ui-parameters"
    d.mkdir(parents=True)
    (d / "B1-bad.json").write_text("{not json", encoding="utf-8")
    ref = tmp_path / ".agents" / "skills" / "ai-dev-product-tests" / "references"
    ref.mkdir(parents=True)
    (ref / "ui-parameters.md").write_text("", encoding="utf-8")
    assert any("B1-bad.json" in e for e in cc.run(tmp_path))


def test_should_not_mutate_input_sheet():
    s = approved([item(decision="approve")])
    before = copy.deepcopy(s)
    cc.sheet_errors(s, "B1-x.json")
    assert s == before


def test_cli_exit_code_is_one_when_errors(tmp_path, capsys):
    d = tmp_path / "docs" / "requirements-confirmation" / "ui-parameters"
    d.mkdir(parents=True)
    (d / "B1-x.json").write_text(json.dumps(sheet(status="DONE")), encoding="utf-8")
    ref = tmp_path / ".agents" / "skills" / "ai-dev-product-tests" / "references"
    ref.mkdir(parents=True)
    (ref / "ui-parameters.md").write_text("", encoding="utf-8")
    assert cc.main(["--root", str(tmp_path)]) == 1
