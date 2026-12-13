Feature: Approval-gated GitWritePort.reset_soft
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-RESET-SOFT-01-1
  Scenario: Denied approval does not move HEAD
    Given HEAD is a reachable descendant of a local ancestor oid
    When reset_soft is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD, the index, and the worktree stay unchanged

  @PD-GIT-RESET-SOFT-01-2
  Scenario: Approved soft reset moves HEAD only
    Given HEAD is a reachable descendant of a local ancestor oid
    When reset_soft is called with granted approval
    Then git reset --soft -- <oid> moves HEAD to that oid
    And the index and worktree stay unchanged
    And no --hard, --mixed, push, or rebase runs

  @PD-GIT-RESET-SOFT-01-3
  Scenario: Missing oid, --hard, and option-like names fail honestly
    Given a local repository
    When reset_soft is called for a missing oid, --hard, -f, or an option-like name
    Then the call fails without mutating HEAD
