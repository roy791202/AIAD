Feature: Approval-gated GitWritePort.reset_mixed
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-RESET-MIXED-01-1
  Scenario: Denied approval does not mixed-reset
    Given HEAD is a reachable descendant of a local ancestor oid
    When reset_mixed is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD, the index, and the worktree stay unchanged

  @PD-GIT-RESET-MIXED-01-2
  Scenario: Approved mixed reset moves HEAD and index
    Given HEAD is a reachable descendant of a local ancestor oid
    When reset_mixed is called with granted approval
    Then git reset --mixed -- <oid> moves HEAD and the index to that oid
    And tracked worktree files are not overwritten as --hard would
    And no --hard, --soft, push, or rebase runs

  @PD-GIT-RESET-MIXED-01-3
  Scenario: Missing oid, --hard, and option-like names fail honestly
    Given a local repository
    When reset_mixed is called for a missing oid, --hard, -f, or an option-like name
    Then the call fails without mutating HEAD
