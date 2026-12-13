Feature: Approval-gated GitWritePort.restore_from_rev
  Background:
    Given a local git repository and GitWritePort adapters

  @PD-GIT-RESTORE-REV-01-1
  Scenario: Denied approval does not restore
    Given a tracked file that differs from a reachable local ancestor oid
    When restore_from_rev is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD, the index, and the worktree stay unchanged

  @PD-GIT-RESTORE-REV-01-2
  Scenario: Approved restore copies one path from a revision into the worktree
    Given a tracked file that differs from a reachable local ancestor oid
    When restore_from_rev is called with granted approval
    Then git restore --source=<oid> --worktree -- <path> writes that blob to the worktree
    And HEAD does not move
    And no --staged, --overlay, -f, reset --hard, checkout of a branch, or push runs

  @PD-GIT-RESTORE-REV-01-3
  Scenario: Missing oid, missing path, and option-like names fail honestly
    Given a local repository
    When restore_from_rev is called for a missing oid, missing path, empty path, .., ., or option-like names
    Then the call fails without mutating HEAD or the worktree
    And no force checkout runs
