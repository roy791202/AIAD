Feature: Approval-gated GitWritePort.submodule_deinit
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SUBMODULE-DEINIT-01-1
  Scenario: Denied approval does not deinit a submodule
    Given a repository with a registered local submodule at vendor/mod
    When submodule_deinit is called with GitWriteApproval denied
    Then the call fails as permission denied
    And .gitmodules, .git/config, and the submodule worktree stay unchanged

  @PD-GIT-SUBMODULE-DEINIT-01-2
  Scenario: Approved submodule_deinit unregisters one path
    Given a repository with a registered local submodule at vendor/mod
    When submodule_deinit is called with granted approval for path vendor/mod
    Then that path is no longer in .git/config submodule
    And no --force, rm -rf of the superproject, or push runs
    And .gitmodules still lists the path unless git itself unregisters only config

  @PD-GIT-SUBMODULE-DEINIT-01-3
  Scenario: Missing path, -f, and option-like names fail honestly
    Given a local repository
    When submodule_deinit is called for a missing path, -f, --force, or --all
    Then the call fails without mutating submodule config
