"""Skills single-source sync: generated copies match and every link resolves."""
import importlib.util
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
_spec = importlib.util.spec_from_file_location("sync_skills", ROOT / "tools" / "skills" / "sync_skills.py")
sync = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(sync)


def test_should_report_in_sync_when_targets_generated():
    assert sync.main(["--check"]) == 0


def test_should_generate_claude_copies_identical_to_sources():
    targets = sync.build_targets()
    local = {p: t for p, t in targets.items() if sync.is_local_only(p)}
    assert local, "應產生 .claude/skills 副本"
    for path, text in local.items():
        src = sync.SRC / path.relative_to(sync.CLAUDE_SKILLS)
        assert src.read_text(encoding="utf-8").replace("\r\n", "\n") == text, path


def test_should_ignore_local_only_targets_when_checking(monkeypatch, tmp_path):
    monkeypatch.setattr(sync, "CLAUDE_SKILLS", tmp_path / "absent" / ".claude" / "skills")
    assert sync.main(["--check"]) == 0


def test_should_resolve_every_link_in_sources_and_targets():
    targets = sync.build_targets()
    sources = {p: p.read_text(encoding="utf-8") for p in sync.SRC.rglob("*.md")}
    assert sync.broken_links({**sources, **targets}) == []


def test_should_flag_broken_link_when_reference_missing(tmp_path):
    fake = tmp_path / "x.md"
    assert sync.broken_links({fake: "[a](missing.md)"}) == [f"{fake}: 連結不存在 missing.md"]


def test_should_keep_always_loaded_files_small():
    for name in ("AGENTS.md", "GEMINI.md", ".github/copilot-instructions.md", "CLAUDE.md"):
        assert (ROOT / name).stat().st_size < 12_000, name


def test_should_not_touch_frozen_requirements_snapshot():
    assert not any("AI_INSTRUCTIONS" in str(p) for p in sync.build_targets())


def test_should_rewrite_links_relative_to_each_target_folder():
    body = "[a](references/x.md) [b](../ai-dev-pipeline/references/y.md)"
    root = sync.to_repo_links(body, sync.ROOT / "AGENTS.md")
    nested = sync.to_repo_links(body, sync.ROOT / ".windsurf" / "rules" / "r.md")
    assert root == f"[a]({sync.REF_ROOT}x.md) [b]({sync.REF_ROOT}y.md)"
    assert nested == f"[a](../../{sync.REF_ROOT}x.md) [b](../../{sync.REF_ROOT}y.md)"


def test_should_flag_repo_root_link_in_nested_file():
    nested = sync.ROOT / ".clinerules" / "x.md"
    assert sync.broken_links({nested: f"[a]({sync.REF_ROOT}ux.md)"}) != []


def test_should_parse_folded_description():
    meta, body = sync.split_frontmatter("---\nname: n\ndescription: >-\n  第一行\n  第二行\n---\n# B\n")
    assert meta["description"] == "第一行 第二行" and body == "# B\n"


TESTS_ID = "ai-dev-product-tests"


def test_should_register_product_tests_skill():
    assert TESTS_ID in sync.SKILL_IDS


def test_should_copy_product_tests_references_to_claude_skills():
    targets = sync.build_targets()
    refs = sorted(p.name for p in targets if p.parent == sync.CLAUDE_SKILLS / TESTS_ID / "references")
    assert "m01-project-definition.md" in refs and "ui-parameters.md" in refs
    # M01–M08 (8) + ui-parameters + 4 UI/UX functional-area references (ux-*) = 13
    assert all(f"ux-{area}.md" in refs for area in ("git", "work-dispatch", "designer", "architecture"))
    assert len(refs) == 13


LANDSCAPE_ID = "ai-dev-factory-landscape"


def test_should_register_factory_landscape_skill_with_three_references():
    assert LANDSCAPE_ID in sync.SKILL_IDS
    targets = sync.build_targets()
    refs = sorted(p.name for p in targets if p.parent == sync.CLAUDE_SKILLS / LANDSCAPE_ID / "references")
    assert refs == ["agent-frameworks.md", "orchestration.md", "spec-methods.md"]


def test_should_route_to_factory_landscape_from_index():
    index = (sync.SRC / sync.INDEX_ID / "SKILL.md").read_text(encoding="utf-8")
    assert f"](../{LANDSCAPE_ID}/SKILL.md)" in index


GENMEDIA_ID = "ai-dev-genmedia-landscape"


def test_should_register_genmedia_landscape_skill_with_three_references():
    assert GENMEDIA_ID in sync.SKILL_IDS
    targets = sync.build_targets()
    refs = sorted(p.name for p in targets if p.parent == sync.CLAUDE_SKILLS / GENMEDIA_ID / "references")
    assert refs == ["hosted-services.md", "local-tools.md", "model-download.md"]


def test_should_route_to_genmedia_landscape_from_index():
    index = (sync.SRC / sync.INDEX_ID / "SKILL.md").read_text(encoding="utf-8")
    assert f"](../{GENMEDIA_ID}/SKILL.md)" in index


def test_should_not_link_to_moved_opencode_repo_in_factory_landscape():
    sources = sorted((sync.SRC / LANDSCAPE_ID).rglob("*.md"))
    assert sources
    stale = [p.name for p in sources if "](https://github.com/sst/opencode)" in p.read_text(encoding="utf-8")]
    assert stale == []


def test_should_rewrite_own_references_for_non_index_skill():
    out = sync.to_repo_links("[m](references/m01.md)", sync.ROOT / "AGENTS.md", TESTS_ID)
    assert out == f"[m](.agents/skills/{TESTS_ID}/references/m01.md)"


def test_should_cover_every_delivery_feature_in_product_tests():
    assert sync.product_test_errors(*sync.load_product_test_inputs()) == []


def _ref(skip: str = "") -> str:
    """A reference with F01 inside the scope section, optionally missing one section."""
    sections = [s for s in sync.TEST_REF_SECTIONS if not (skip and skip in s)]
    return sections[0] + "\nF01\n" + "\n".join(sections[1:]) + "\n"


def test_should_flag_feature_missing_from_product_tests():
    errors = sync.product_test_errors(["PD-P1-F01-DELIVERY-01", "PD-P1-F99-DELIVERY-01"], {"m.md": _ref()})
    assert errors == ["F99：沒有出現在任何產品測試參考檔的「1. 範圍與來源」"]


def test_should_flag_reference_missing_required_section():
    errors = sync.product_test_errors(["PD-P1-F01-DELIVERY-01"], {"m.md": _ref(skip="6.")})
    assert errors == ["m.md：缺少段落 ## 6. 驗證段"]


def test_should_ignore_feature_mentioned_outside_scope_section():
    sections = list(sync.TEST_REF_SECTIONS)
    ref = sections[0] + "\n" + "\n".join(sections[1:]) + "\nF01\n"
    assert sync.product_test_errors(["PD-P1-F01-DELIVERY-01"], {"m.md": ref}) != []


_MAP = "| 模組 | 功能 | 參考檔 |\n|---|---|---|\n| M01 | F01 | [m.md](references/m.md) |\n"


def test_should_pass_mapping_check_for_real_index():
    ids, refs = sync.load_product_test_inputs()
    assert sync.mapping_errors(ids, sync.load_product_test_index(), refs) == []


def test_should_flag_mapped_reference_file_missing():
    errors = sync.mapping_errors(["PD-P1-F01-DELIVERY-01"], _MAP, {})
    assert errors == ["m.md：對照表指向的參考檔不存在"]


def test_should_flag_feature_absent_from_mapping_table():
    errors = sync.mapping_errors(["PD-P1-F01-DELIVERY-01", "PD-P1-F02-DELIVERY-01"], _MAP, {"m.md": ""})
    assert errors == ["F02：對照表沒有對應的參考檔"]


def test_should_flag_reference_file_not_in_mapping_table():
    errors = sync.mapping_errors(["PD-P1-F01-DELIVERY-01"], _MAP, {"m.md": "", "extra.md": ""})
    assert errors == ["extra.md：沒有列在對照表"]


UI_EDITOR_ID = "ai-dev-ui-editor-tests"
UI_EDITOR_FUNCTION_REFS = [
    "canvas-view.md",
    "components-variants.md",
    "files-codegen.md",
    "interaction-preview.md",
    "large-documents.md",
    "layout-responsive.md",
    "properties-styles.md",
    "selection-transform.md",
    "text-assets.md",
    "undo-clipboard-keyboard.md",
]
UI_EDITOR_REFS = sorted(UI_EDITOR_FUNCTION_REFS + ["market-tools.md"])
UI_EDITOR_SRC = sync.SRC / UI_EDITOR_ID


def _ui_editor_entries():
    """(file name, heading, body) of every function entry, read from the source files."""
    for name in UI_EDITOR_FUNCTION_REFS:
        text = (UI_EDITOR_SRC / "references" / name).read_text(encoding="utf-8")
        for block in re.split(r"^### ", text, flags=re.M)[1:]:
            heading, body = block.split("\n", 1)
            yield name, heading, re.split(r"^## ", body, flags=re.M)[0]


def _ui_editor_cases(body):
    """Case rows `| 類別 | 輸入 | 預期 | 層 | 依據 |` of one entry."""
    for line in body.splitlines():
        cells = [c.strip() for c in re.split(r"(?<!\\)\|", line)[1:-1]]
        if len(cells) == 5 and cells[0] in {"正常", "邊界", "無效輸入", "失敗"}:
            yield cells


def test_should_register_ui_editor_tests_skill():
    assert UI_EDITOR_ID in sync.SKILL_IDS
    targets = sync.build_targets()
    refs = sorted(p.name for p in targets if p.parent == sync.CLAUDE_SKILLS / UI_EDITOR_ID / "references")
    assert refs == UI_EDITOR_REFS


def test_should_list_every_ui_editor_reference_in_its_route_table():
    skill = (UI_EDITOR_SRC / "SKILL.md").read_text(encoding="utf-8")
    table = [line for line in skill.splitlines() if line.startswith("|")]
    linked = sorted(re.findall(r"\]\(references/([a-z-]+\.md)\)", "\n".join(table)))
    assert linked == UI_EDITOR_REFS
    assert sorted(p.name for p in (UI_EDITOR_SRC / "references").iterdir()) == UI_EDITOR_REFS


def test_should_route_to_ui_editor_tests_from_index_and_phase_skills():
    for skill_id in (sync.INDEX_ID, "ai-dev-implementation", "ai-dev-pr-acceptance"):
        text = (sync.SRC / skill_id / "SKILL.md").read_text(encoding="utf-8")
        assert f"](../{UI_EDITOR_ID}/SKILL.md)" in text, skill_id


def test_should_point_to_ui_editor_tests_from_product_tests_designer():
    product = sync.SRC / "ai-dev-product-tests"
    rows = [
        line
        for line in (product / "SKILL.md").read_text(encoding="utf-8").splitlines()
        if line.startswith("| Designer |")
    ]
    assert len(rows) == 1
    assert f"](../{UI_EDITOR_ID}/SKILL.md)" in rows[0]
    designer = (product / "references" / "ux-designer.md").read_text(encoding="utf-8")
    assert f"](../../{UI_EDITOR_ID}/SKILL.md)" in designer


def test_should_keep_every_ui_editor_entry_complete():
    entries = list(_ui_editor_entries())
    assert {name for name, _, _ in entries} == set(UI_EDITOR_FUNCTION_REFS)
    for name, heading, body in entries:
        where = f"{name}: {heading}"
        for label in ("**做什麼**", "**市面工具**", "**我們的現況**", "**案例**", "**常見錯誤**"):
            assert label in body, f"{where} {label}"
        assert "](https://" in body, where
        assert re.search(r"\*\*我們的現況\*\*：(有|部分|沒有)。", body), where
        classes = {cells[0] for cells in _ui_editor_cases(body)}
        assert classes == {"正常", "邊界", "無效輸入", "失敗"}, where


def test_should_mark_every_ui_editor_case_as_approved_or_reference():
    for name, heading, body in _ui_editor_entries():
        for cells in _ui_editor_cases(body):
            basis = cells[4]
            where = f"{name}: {heading}: {cells}"
            assert all(cells), where
            # An approved case names the rule or confirmation entry that approves it.
            # Only three other sources count: M03 and M04 rules under 正式核准, and the C1 contract card.
            approved = re.fullmatch(
                r"已核准（(R-UI-\d\d|R-DSGN-\d\d|UIP-B\d-\d\d|R-M03-0[1-3]|R-M04-0[1-8]"
                r"|C1 保存契約，PD-UIALIGN-DESIGNER-PERSIST-01)）",
                basis,
            )
            assert approved or basis == "參考", where


def test_should_name_only_known_rules_in_approved_ui_editor_cases():
    product = sync.SRC / "ai-dev-product-tests" / "references"
    names = ("ui-parameters.md", "ux-designer.md", "m03-architecture-ui-design.md", "m04-documents-history.md")
    known = "".join((product / n).read_text(encoding="utf-8") for n in names)
    known += "".join(
        p.read_text(encoding="utf-8")
        for p in (sync.ROOT / "docs/requirements-confirmation/ui-parameters").glob("B[45]-*.json")
    )
    for name, heading, body in _ui_editor_entries():
        for cells in _ui_editor_cases(body):
            for rule in re.findall(r"R-UI-\d\d|R-DSGN-\d\d|R-M0\d-\d\d|UIP-B\d-\d\d", cells[4]):
                assert rule in known, f"{name}: {heading}: {rule}"


def test_should_not_call_an_undecided_ui_editor_rule_approved():
    # Undo scope (R-UI-28) is undecided and the Form layout (UIP-B4-08) is deferred.
    for name, heading, body in _ui_editor_entries():
        for cells in _ui_editor_cases(body):
            assert not re.search(r"R-UI-28|UIP-B4-08", cells[4]), f"{name}: {heading}: {cells}"


def test_should_list_every_cited_ui_editor_page_as_opened():
    refs = UI_EDITOR_SRC / "references"
    link = re.compile(r"\]\((https://[^)\s]+)\)")
    opened = set(link.findall((refs / "market-tools.md").read_text(encoding="utf-8")))
    for name in UI_EDITOR_FUNCTION_REFS:
        missing = set(link.findall((refs / name).read_text(encoding="utf-8"))) - opened
        assert missing == set(), name


def test_should_keep_the_list_of_unverified_ui_tools():
    text = (UI_EDITOR_SRC / "references" / "market-tools.md").read_text(encoding="utf-8")
    sections = re.split(r"^## ", text, flags=re.M)
    unverified = [s for s in sections if "未查證" in s.split("\n", 1)[0]]
    assert len(unverified) == 1
    rows = [line for line in unverified[0].splitlines() if line.startswith("| ")][1:]
    for tool in ("Webflow", "RAD Studio", "Adobe XD", "InVision", "Glade", "Lazarus", "ProtoPie"):
        assert any(row.startswith(f"| {tool}") for row in rows), tool
    assert "](https://" not in unverified[0]
