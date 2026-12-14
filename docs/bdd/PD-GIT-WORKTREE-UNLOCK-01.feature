Feature: Approval-gated GitWritePort.unlock_worktree
  Background:
    Given GitWritePort adapters

  @PD-GIT-WORKTREE-UNLOCK-01-1
  Scenario: Denied approval does not unlock a worktree
    Given a locked linked worktree exists under dest
    When unlock_worktree is called with GitWriteApproval denied
    Then the call fails as permission denied
    And dest remains locked

  @PD-GIT-WORKTREE-UNLOCK-01-2
  Scenario: Approved unlock clears the lock on a linked worktree
    Given a locked linked worktree exists under dest
    When unlock_worktree is called with granted approval
    Then git worktree list shows dest as unlocked
    And the worktree files are unchanged
    And no --force / -f / lock / remove / prune / reset --hard

  @PD-GIT-WORKTREE-UNLOCK-01-3
  Scenario: Main worktree, missing dest, already unlocked, and option-like paths fail honestly
    Given dest is the main worktree, missing, already unlocked, or option-like
    When unlock_worktree is called
    Then the call fails without --force
    And remaining worktrees stay registered
