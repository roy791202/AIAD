Feature: Approval-gated GitWritePort.submodule_absorbgitdirs
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-SUBMODULE-ABSORB-01-1
  Scenario: Denied approval does not absorb a submodule git dir
    Given a repository with a registered local submodule whose git dir lives under vendor/mod/.git
    When submodule_absorbgitdirs is called with GitWriteApproval denied
    Then the call fails as permission denied
    And vendor/mod/.git remains a directory

  @PD-GIT-SUBMODULE-ABSORB-01-2
  Scenario: Approved submodule_absorbgitdirs moves one git dir into the superproject
    Given a repository with a registered local submodule at vendor/mod whose git dir is still under vendor/mod/.git
    When submodule_absorbgitdirs is called with granted approval for path vendor/mod
    Then the submodule git dir lives under .git/modules
    And vendor/mod/.git is a gitfile
    And no fetch, clone, --force, or push runs

  @PD-GIT-SUBMODULE-ABSORB-01-3
  Scenario: Missing path, option-like names, and --force fail honestly
    Given a local repository
    When submodule_absorbgitdirs is called for a missing path, --force, -f, or --recursive
    Then the call fails without moving git dirs
