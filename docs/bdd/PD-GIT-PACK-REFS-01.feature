Feature: Approval-gated GitWritePort.pack_refs
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-PACK-REFS-01-1
  Scenario: Denied approval does not pack refs
    Given a repository with a loose refs/heads/topic file
    When pack_refs is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the loose topic ref file still exists

  @PD-GIT-PACK-REFS-01-2
  Scenario: Approved pack_refs packs all refs
    Given a local repository with at least one loose branch ref
    When pack_refs is called with granted approval
    Then git pack-refs --all -- runs
    And packed-refs contains that branch
    And no --prune, --delete, fetch, push, or update-ref rewrite of HEAD runs

  @PD-GIT-PACK-REFS-01-3
  Scenario: Option-like extra names fail honestly
    Given a local repository
    When pack_refs is called with option-like extra names such as --prune, --delete, or --force
    Then the call fails without rewriting packed-refs
    And HEAD stays unchanged
