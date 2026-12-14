Feature: Approval-gated GitWritePort.prune_worktrees
  Background:
    Given GitWritePort adapters

  @PD-GIT-WORKTREE-PRUNE-01-1
  Scenario: Denied approval does not prune stale worktree records
    Given a stale worktree gitdir remains after dest was deleted
    When prune_worktrees is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the stale gitdir record still exists

  @PD-GIT-WORKTREE-PRUNE-01-2
  Scenario: Approved prune drops stale records only
    Given a stale worktree record and an intact linked worktree
    When prune_worktrees is called with granted approval
    Then only the stale record is gone
    And the intact worktree remains
    And no --expire=now / --dry-run / --verbose / -v / worktree remove / --force

  @PD-GIT-WORKTREE-PRUNE-01-3
  Scenario: Occupied worktrees and option-like repo paths fail honestly
    Given prune would need --force or the repo path is option-like
    When prune_worktrees is called
    Then the call fails without removing live worktrees
