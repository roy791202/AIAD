Feature: Approval-gated GitWritePort.submodule_update
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SUBMODULE-UPDATE-01-1
  Scenario: Denied approval does not update a submodule
    Given a repository with a registered local submodule at vendor/mod
    When submodule_update is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the submodule gitlink, worktree, and HEAD stay unchanged

  @PD-GIT-SUBMODULE-UPDATE-01-2
  Scenario: Approved submodule_update checks out the recorded gitlink SHA
    Given a repository with a registered local submodule at vendor/mod
    When submodule_update is called with granted approval for path vendor/mod
    Then the submodule worktree matches the superproject gitlink
    And no --remote, --force, nested --recursive, fetch of http(s), or push runs

  @PD-GIT-SUBMODULE-UPDATE-01-3
  Scenario: Missing path, option-like names, and --remote fail honestly
    Given a local repository
    When submodule_update is called for a missing path, -f, --remote, or --
    Then the call fails without mutating gitlinks or submodule worktrees
