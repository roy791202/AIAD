Feature: Approval-gated GitWritePort.gc
  Background:
    Given GitWritePort adapters

  @PD-GIT-GC-01-1
  Scenario: Denied approval does not run git gc
    Given a local repository with reachable objects
    When gc is called with GitWriteApproval denied
    Then the call fails as permission denied
    And HEAD, the worktree, and refs stay unchanged

  @PD-GIT-GC-01-2
  Scenario: Approved gc packs without rewriting history
    Given a local repository with reachable objects
    When gc is called with granted approval
    Then the call succeeds
    And HEAD, branch names, and the worktree stay unchanged
    And no --prune=now / --aggressive / --force / -f / reset --hard / push

  @PD-GIT-GC-01-3
  Scenario: Option-like extra arguments fail honestly
    Given a local repository
    When gc is called with --prune=now, --aggressive, --force, or -q as the method itself
    Then the call fails without mutating refs
    And reachable objects remain reachable
