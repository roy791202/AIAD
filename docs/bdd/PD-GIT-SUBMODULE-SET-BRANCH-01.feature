Feature: Approval-gated GitWritePort.submodule_set_branch
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SUBMODULE-SET-BRANCH-01-1
  Scenario: Denied approval does not set a submodule branch
    Given a repository with a registered local submodule at vendor/mod
    When submodule_set_branch is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .gitmodules branch stays unchanged

  @PD-GIT-SUBMODULE-SET-BRANCH-01-2
  Scenario: Approved submodule_set_branch records one tracking branch
    Given a repository with a registered local submodule at vendor/mod
    When submodule_set_branch is called with granted approval for path vendor/mod and branch name main
    Then .gitmodules branch for vendor/mod is main
    And no fetch, --remote update, --force, or push runs

  @PD-GIT-SUBMODULE-SET-BRANCH-01-3
  Scenario: Missing path, option-like names, and -f fail honestly
    Given a local repository
    When submodule_set_branch is called for a missing path, --force, -f, or a --default combined with a non-empty branch
    Then the call fails without mutating .gitmodules
