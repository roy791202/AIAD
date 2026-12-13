Feature: Approval-gated GitWritePort.revert
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-REVERT-01-1
  Scenario: Denied approval does not revert
    Given a reachable local commit oid
    When revert is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD and the worktree stay unchanged

  @PD-GIT-REVERT-01-2
  Scenario: Approved revert prepares an inverse changeset without committing
    Given a reachable local commit oid
    When revert is called with granted approval
    Then git revert --no-commit -- <oid> applied that inverse in the worktree and index
    And HEAD is not moved and no push, rebase, or cherry-pick runs

  @PD-GIT-REVERT-01-3
  Scenario: Missing oid, merge commits without mainline, and option-like names fail honestly
    Given a local repository
    When revert is called for a missing oid, -n as the oid, --abort, or an option-like name
    Then the call fails without mutating HEAD
