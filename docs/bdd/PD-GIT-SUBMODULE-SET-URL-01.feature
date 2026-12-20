Feature: Approval-gated GitWritePort.submodule_set_url
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SUBMODULE-SET-URL-01-1
  Scenario: Denied approval does not change a submodule URL
    Given a repository with a registered local submodule at vendor/mod
    When submodule_set_url is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .gitmodules and .git/config submodule URLs stay unchanged

  @PD-GIT-SUBMODULE-SET-URL-01-2
  Scenario: Approved submodule_set_url rewrites one local/file URL
    Given a repository with a registered local submodule at vendor/mod
    When submodule_set_url is called with granted approval for path vendor/mod and a local file:// URL
    Then .gitmodules url for vendor/mod matches the new local URL
    And no fetch, clone, --remote, http(s) rewrite, or push runs

  @PD-GIT-SUBMODULE-SET-URL-01-3
  Scenario: Missing path, option-like names, and non-local URLs fail honestly
    Given a local repository
    When submodule_set_url is called for a missing path, --force, or an http(s)/ssh/git:// URL
    Then the call fails without mutating .gitmodules or .git/config
