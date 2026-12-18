Feature: Approval-gated GitWritePort.submodule_add
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SUBMODULE-ADD-01-1
  Scenario: Denied approval does not add a submodule
    Given a local git repository and a valid relative submodule URL
    When submodule_add is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .gitmodules, the index, and the worktree stay unchanged

  @PD-GIT-SUBMODULE-ADD-01-2
  Scenario: Approved submodule_add records one path at a local URL
    Given a local git repository and a valid relative submodule URL
    When submodule_add is called with granted approval for path vendor/mod
    Then .gitmodules lists that path
    And gitlink is staged
    And no --force, --recursive parent clone, or remote push runs

  @PD-GIT-SUBMODULE-ADD-01-3
  Scenario: Duplicate path, option-like names, and non-local URLs fail honestly
    Given a local repository
    When submodule_add is called for an existing path, -f, --reference, or http URL
    Then the call fails without mutating .gitmodules
