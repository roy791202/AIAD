Feature: Approval-gated GitWritePort.submodule_sync
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SUBMODULE-SYNC-01-1
  Scenario: Denied approval does not sync submodule URLs
    Given a repository with a registered local submodule whose .gitmodules URL differs from .git/config
    When submodule_sync is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .git/config submodule URL stays unchanged

  @PD-GIT-SUBMODULE-SYNC-01-2
  Scenario: Approved submodule_sync copies the local .gitmodules URL into config
    Given a repository with a registered local submodule at vendor/mod
    When submodule_sync is called with granted approval for path vendor/mod
    Then .git/config submodule.url matches .gitmodules
    And no fetch, clone, --recursive nested update, http(s) rewrite, or push runs

  @PD-GIT-SUBMODULE-SYNC-01-3
  Scenario: Missing path, option-like names, and non-local .gitmodules URLs fail honestly
    Given a local repository
    When submodule_sync is called for a missing path, --recursive, -f, or a submodule whose URL is http(s)
    Then the call fails without mutating .git/config
