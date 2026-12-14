Feature: Approval-gated GitWritePort.lock_worktree
  Background:
    Given GitWritePort adapters

  @PD-GIT-WORKTREE-LOCK-01-1
  Scenario: Denied approval does not lock a worktree
    Given a linked worktree exists under dest
    When lock_worktree is called with GitWriteApproval denied
    Then the call fails as permission denied
    And dest remains unlocked

  @PD-GIT-WORKTREE-LOCK-01-2
  Scenario: Approved lock marks a linked worktree locked
    Given a linked unlocked worktree exists under dest
    When lock_worktree is called with granted approval
    Then git worktree list shows dest as locked
    And the worktree files are unchanged
    And no --force / -f / unlock / remove / prune / reset --hard

  @PD-GIT-WORKTREE-LOCK-01-3
  Scenario: Main worktree, missing dest, already locked, and option-like paths fail honestly
    Given dest is the main worktree, missing, already locked, or option-like
    When lock_worktree is called
    Then the call fails without --force
    And remaining worktrees stay registered
