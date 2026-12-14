Feature: Approval-gated GitWritePort.reset_hard
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-RESET-HARD-01-1
  Scenario: Denied approval does not hard-reset
    Given a repository with a reachable commit oid and a dirty worktree
    When reset_hard is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD, the index, and the worktree stay unchanged

  @PD-GIT-RESET-HARD-01-2
  Scenario: Approved hard reset moves HEAD and overwrites tracked files
    Given a repository with a reachable ancestor oid
    When reset_hard is called with granted approval
    Then git reset --hard -- <oid> updates HEAD, the index, and tracked worktree files
    And no --force / -f / --force-with-lease / push / merge / rebase / checkout runs

  @PD-GIT-RESET-HARD-01-3
  Scenario: Missing oid, option-like names, and unborn HEAD fail honestly
    Given a local repository
    When reset_hard is called with a missing oid, empty oid, or names like --force / -f / --soft
    Then the call fails without mutating HEAD
    And untracked files remain on disk
