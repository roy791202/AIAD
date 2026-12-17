"""TDD for the thin factory contract loader (L2 design, lazy)."""

import pytest

from factory_config import (
    FactoryConfig,
    FactoryConfigError,
    default_config,
    config_from_mapping,
)


def test_default_reproduces_hardcoded_behaviour():
    c = default_config()
    assert c.board_source == "docs/board.json"
    assert c.feature_prefix == "feature/{id}-"
    assert c.release_pattern == r"^(release|hotfix)/"
    assert c.pr_id_match == "boundary"
    labels = {p.label for p in c.protected_paths}
    assert labels == {"spec-change", "guard-change"}


def test_from_mapping_builds_fields():
    raw = {
        "board": {"source": "a/b.json"},
        "branch": {"feature_prefix": "feat/{id}/", "release_pattern": "^ship/"},
        "pr": {"id_match": "contains"},
        "identity": {"name_token": "EluSlot"},
        "protected_paths": [{"pattern": "^secret/", "label": "sec", "message": "X {files}"}],
    }
    c = config_from_mapping(raw)
    assert c.board_source == "a/b.json"
    assert c.release_pattern == "^ship/"
    assert c.pr_id_match == "contains"
    assert c.name_token == "EluSlot"
    assert c.protected_paths[0].label == "sec"


def test_lazy_does_not_check_board_file_exists():
    # board.source points nowhere; building the config must NOT raise.
    c = config_from_mapping({"board": {"source": "does/not/exist.json"}})
    assert c.board_source == "does/not/exist.json"


def test_bad_regex_raises():
    with pytest.raises(FactoryConfigError):
        config_from_mapping({"branch": {"release_pattern": "("}})


def test_bad_pr_id_match_raises():
    with pytest.raises(FactoryConfigError):
        config_from_mapping({"pr": {"id_match": "fuzzy"}})


def test_feature_prefix_must_have_id_placeholder():
    with pytest.raises(FactoryConfigError):
        config_from_mapping({"branch": {"feature_prefix": "feature/"}})


def test_protected_path_needs_pattern_and_label():
    with pytest.raises(FactoryConfigError):
        config_from_mapping({"protected_paths": [{"pattern": "x"}]})
