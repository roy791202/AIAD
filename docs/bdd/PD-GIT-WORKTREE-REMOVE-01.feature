Feature: Approval-gated GitWritePort.remove_worktree
  Background:
    Given GitWritePort adapters

  @PD-GIT-WORKTREE-REMOVE-01-1
  Scenario: Denied approval does not remove a worktree
    Given a linked worktree exists under dest
    When remove_worktree is called with GitWriteApproval denied
    Then the call fails as permission denied
    And the dest directory and gitdir still exist

  @PD-GIT-WORKTREE-REMOVE-01-2
  Scenario: Approved remove unregisters a clean linked worktree
    Given a linked worktree exists under dest with a clean worktree
    When remove_worktree is called with granted approval
    Then dest is gone from git worktree list
    And the main worktree is unchanged
    And no --force / -f / reset --hard / checkout ran

  @PD-GIT-WORKTREE-REMOVE-01-3
  Scenario: Main worktree, dirty dest, missing dest, and option-like paths fail honestly
    Given dest is the main worktree, dirty, missing, or option-like
    When remove_worktree is called
    Then the call fails without --force
    And remaining worktrees stay registered
